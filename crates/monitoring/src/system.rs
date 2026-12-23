//! Host resources and processes, for the agent.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use monitorly_core::{
    agent::{DiskMetrics, HostMetrics},
    check::{CheckOutcome, CheckStatus, FailureKind, ProcessCheck, SystemCheck},
    now_ms,
};
use serde_json::{Value, json};
use sysinfo::{
    Disk, DiskRefreshKind, Disks, Networks, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind,
};

use crate::{
    Run,
    net::{self, Fail, Result, clip},
};

/// Readings younger than this are reused. Shorter windows make CPU and network rates jumpy.
const FRESH: Duration = Duration::from_secs(2);
const FIRST_WINDOW: Duration = Duration::from_millis(250);

/// Measures rates between consecutive calls, shared by everyone who asks.
#[derive(Default)]
pub(crate) struct Sampler(Mutex<Option<State>>);

struct State {
    system: System,
    disks: Disks,
    networks: Networks,
    taken: Instant,
    last: Option<Sample>,
}

#[derive(Clone, Default)]
pub(crate) struct Sample {
    pub metrics: HostMetrics,
    /// `None` on Windows, which has no load average.
    pub load1: Option<f64>,
}

impl Sampler {
    /// Blocks for [`FIRST_WINDOW`] on the first call.
    pub fn sample(&self) -> Sample {
        let mut guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.is_none() {
            let (Ok(mut system), Ok(disks), Ok(networks)) =
                (System::new(), Disks::new(), Networks::new_with_refreshed_list())
            else {
                tracing::warn!("resource usage cannot be read on this platform");
                return Sample {
                    metrics: HostMetrics { at: now_ms(), ..HostMetrics::default() },
                    load1: None,
                };
            };
            system.refresh_cpu_usage();
            std::thread::sleep(FIRST_WINDOW);
            let taken = Instant::now() - FIRST_WINDOW;
            *guard = Some(State { system, disks, networks, taken, last: None });
        }
        let Some(state) = guard.as_mut() else { return Sample::default() };
        match &state.last {
            Some(last) if state.taken.elapsed() < FRESH => last.clone(),
            _ => state.refresh(),
        }
    }
}

fn physical(interface: &str) -> bool {
    // Container and bridge traffic also passes through a physical interface and would count twice.
    !["lo", "veth", "docker", "br-", "virbr", "cni", "flannel", "Loopback"]
        .iter()
        .any(|p| interface.starts_with(p))
}

fn relevant(d: &Disk) -> bool {
    let fs = d.file_system().to_string_lossy().to_lowercase();
    let root = d.mount_point() == std::path::Path::new("/");
    let image = ["squashfs", "iso9660", "erofs", "udf", "cdfs"].contains(&fs.as_str());
    // Inside a container the root file system is an overlay and the only disk there is.
    let virtual_fs = ["overlay", "tmpfs", "devtmpfs", "ramfs"].contains(&fs.as_str()) && !root;
    d.total_space() > 0 && !image && !virtual_fs
}

impl State {
    fn refresh(&mut self) -> Sample {
        let elapsed = self.taken.elapsed().as_secs_f64().max(0.001);
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        self.networks.refresh(true);
        self.disks.refresh_specifics(true, DiskRefreshKind::nothing().with_storage());
        self.taken = Instant::now();

        let (rx, tx) = self
            .networks
            .iter()
            .filter(|(name, _)| physical(&name.to_string_lossy()))
            .fold((0u64, 0u64), |(rx, tx), (_, n)| (rx + n.received(), tx + n.transmitted()));
        // The same device can be mounted several times.
        let mut seen = std::collections::BTreeSet::new();
        let mut disks: Vec<_> = self.disks.iter().filter(|d| relevant(d)).collect();
        disks.sort_by_key(|d| d.mount_point().as_os_str().len());
        let disks = disks
            .into_iter()
            .filter(|d| d.name().is_empty() || cfg!(windows) || seen.insert(d.name().to_owned()))
            .map(|d| DiskMetrics {
                mount: d.mount_point().to_string_lossy().into_owned(),
                used: d.total_space().saturating_sub(d.available_space()),
                total: d.total_space(),
            })
            .collect();
        let load1 = if cfg!(windows) { None } else { System::load_average().ok().map(|l| l.one) };
        let metrics = HostMetrics {
            at: now_ms(),
            cpu_pct: round(f64::from(self.system.global_cpu_usage())),
            memory_used: self.system.used_memory(),
            memory_total: self.system.total_memory(),
            swap_used: self.system.used_swap(),
            swap_total: self.system.total_swap(),
            load1: load1.unwrap_or(0.0),
            net_rx_bps: (rx as f64 * 8.0 / elapsed).round(),
            net_tx_bps: (tx as f64 * 8.0 / elapsed).round(),
            uptime_secs: System::uptime().unwrap_or(0),
            disks,
        };
        let sample = Sample { metrics, load1 };
        self.last = Some(sample.clone());
        sample
    }
}

fn round(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn percent(used: u64, total: u64) -> f64 {
    if total == 0 { 0.0 } else { round(used as f64 * 100.0 / total as f64) }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| Fail::new(FailureKind::Internal, "Reading the state of this machine failed"))
}

pub(crate) async fn check(run: &Run<'_>, sampler: &Arc<Sampler>, c: &SystemCheck) -> Result<CheckOutcome> {
    if !run.local.system {
        return Err(Fail::blocked("Resource checks are not enabled on this machine"));
    }
    run.stage("reading resource usage");
    let sampler = sampler.clone();
    let sample = blocking(move || sampler.sample()).await?;
    judge(c, &sample)
}

fn same_mount(a: &str, b: &str) -> bool {
    let trim = |s: &str| {
        let t = s.trim().trim_end_matches(['/', '\\']);
        if cfg!(windows) { t.to_lowercase() } else { t.to_owned() }
    };
    trim(a) == trim(b)
}

fn judge(c: &SystemCheck, s: &Sample) -> Result<CheckOutcome> {
    let m = &s.metrics;
    if m.memory_total == 0 {
        return Err(Fail::new(FailureKind::Internal, "Resource usage cannot be read on this machine"));
    }
    let memory = percent(m.memory_used, m.memory_total);
    let network = (m.net_rx_bps + m.net_tx_bps) / 1e6;
    let wanted = c.disk.as_deref().filter(|d| !d.trim().is_empty());
    let disks: Vec<_> = m
        .disks
        .iter()
        .filter(|d| wanted.is_none_or(|w| same_mount(w, &d.mount)))
        .map(|d| (d.mount.as_str(), percent(d.used, d.total)))
        .collect();
    if let (Some(w), true) = (wanted, disks.is_empty()) {
        return Err(Fail::new(FailureKind::Internal, format!("There is no disk mounted at {}", clip(w, 80))));
    }
    let mut problems = Vec::new();
    let mut limit = |what: &str, value: f64, max: Option<f64>, unit: &str| {
        if let Some(max) = max.filter(|max| value > *max) {
            problems.push(format!("{what} is {}{unit}, the limit is {}{unit}", round(value), round(max)));
        }
    };
    limit("CPU usage", m.cpu_pct, c.max_cpu_pct, "%");
    limit("Memory usage", memory, c.max_memory_pct, "%");
    for (mount, used) in &disks {
        limit(&format!("Disk usage of {}", clip(mount, 60)), *used, c.max_disk_pct, "%");
    }
    match s.load1 {
        Some(load) => limit("Load", load, c.max_load1, ""),
        None if c.max_load1.is_some() => {
            return Err(Fail::new(FailureKind::Internal, "This machine does not report a load average"));
        }
        None => {}
    }
    limit("Network traffic", network, c.max_network_mbps, " Mbit/s");

    let details = std::collections::BTreeMap::from([
        ("cpu_pct".to_owned(), Value::from(m.cpu_pct)),
        ("memory_pct".to_owned(), memory.into()),
        (
            "disks".to_owned(),
            disks.iter().map(|(mount, used)| json!({"mount": mount, "used_pct": used})).collect(),
        ),
        ("load1".to_owned(), s.load1.map(|l| (l * 100.0).round() / 100.0).into()),
        ("network_mbps".to_owned(), ((network * 100.0).round() / 100.0).into()),
        ("uptime_secs".to_owned(), m.uptime_secs.into()),
    ]);
    Ok(if problems.is_empty() {
        let message = format!("CPU {}%, memory {memory}%", m.cpu_pct);
        net::outcome(CheckStatus::Up, None, None, message, details)
    } else {
        net::outcome(CheckStatus::Down, Some(FailureKind::Threshold), None, problems.join("; "), details)
    })
}

fn bare(name: &str) -> &str {
    let name = name.trim();
    match name.len().checked_sub(4).and_then(|i| name.split_at_checked(i)) {
        Some((stem, ext)) if ext.eq_ignore_ascii_case(".exe") => stem,
        _ => name,
    }
}

fn same_process(candidate: &str, wanted: &str) -> bool {
    let (a, b) = (bare(candidate), bare(wanted));
    if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b }
}

pub(crate) async fn process(run: &Run<'_>, c: &ProcessCheck) -> Result<CheckOutcome> {
    if !run.local.process {
        return Err(Fail::blocked("Process checks are not enabled on this machine"));
    }
    run.stage("listing processes");
    let wanted = c.name.trim().to_owned();
    let count = blocking(move || {
        let mut system = System::new().ok()?;
        let kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::Always).with_cmd(UpdateKind::Always);
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        let file = |p: &std::path::Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
        let matches = |p: &&sysinfo::Process| {
            // Linux cuts the name after 15 bytes, so longer names are compared with the program file.
            p.thread_kind().is_none()
                && (same_process(&p.name().to_string_lossy(), &wanted)
                    || p.exe().and_then(file).is_some_and(|n| same_process(&n, &wanted))
                    || p.cmd()
                        .first()
                        .and_then(|a| file(a.as_ref()))
                        .is_some_and(|n| same_process(&n, &wanted)))
        };
        Some(system.processes().values().filter(matches).count())
    })
    .await?
    .ok_or_else(|| Fail::new(FailureKind::Internal, "Processes cannot be listed on this machine"))?;
    let name = clip(&c.name, 80);
    let plural = |n: usize| if n == 1 { "process" } else { "processes" };
    let details = std::collections::BTreeMap::from([("process_count".to_owned(), Value::from(count))]);
    let min = c.min_count.max(1) as usize;
    Ok(if count >= min {
        net::outcome(
            CheckStatus::Up,
            None,
            None,
            format!("{count} {name} {} running", plural(count)),
            details,
        )
    } else {
        let message = match count {
            0 => format!("{name} is not running"),
            n => format!("{n} {name} {} running, expected at least {min}", plural(n)),
        };
        net::outcome(CheckStatus::Down, Some(FailureKind::Threshold), None, message, details)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Sample {
        let disk = |mount: &str, used| DiskMetrics { mount: mount.into(), used, total: 100 };
        let metrics = HostMetrics {
            cpu_pct: 40.0,
            memory_used: 80,
            memory_total: 100,
            net_rx_bps: 3e6,
            net_tx_bps: 2e6,
            disks: vec![disk("/", 50), disk("/data", 95)],
            ..HostMetrics::default()
        };
        Sample { metrics, load1: Some(1.5) }
    }

    fn message(c: SystemCheck) -> (CheckStatus, String) {
        let o = judge(&c, &sample()).unwrap();
        (o.status, o.message)
    }

    #[test]
    fn thresholds() {
        let none = SystemCheck::default();
        assert_eq!(message(none.clone()).0, CheckStatus::Up);
        for (c, want) in [
            (SystemCheck { max_cpu_pct: Some(39.0), ..none.clone() }, "CPU usage is 40%, the limit is 39%"),
            (
                SystemCheck { max_memory_pct: Some(79.5), ..none.clone() },
                "Memory usage is 80%, the limit is 79.5%",
            ),
            (
                SystemCheck { max_disk_pct: Some(90.0), ..none.clone() },
                "Disk usage of /data is 95%, the limit is 90%",
            ),
            (SystemCheck { max_load1: Some(1.0), ..none.clone() }, "Load is 1.5, the limit is 1"),
            (
                SystemCheck { max_network_mbps: Some(4.0), max_cpu_pct: Some(1.0), ..none.clone() },
                "CPU usage is 40%, the limit is 1%; Network traffic is 5 Mbit/s, the limit is 4 Mbit/s",
            ),
        ] {
            assert_eq!(message(c), (CheckStatus::Down, want.to_owned()));
        }
        let root_only = SystemCheck { max_disk_pct: Some(90.0), disk: Some("/".into()), ..none.clone() };
        assert_eq!(message(root_only).0, CheckStatus::Up);
        let missing = SystemCheck { disk: Some("/nope".into()), ..none.clone() };
        assert_eq!(judge(&missing, &sample()).unwrap_err().message, "There is no disk mounted at /nope");
        let no_load = Sample { load1: None, ..sample() };
        assert!(judge(&SystemCheck { max_load1: Some(1.0), ..none }, &no_load).is_err());
    }

    #[test]
    fn names() {
        assert!(same_process("nginx.exe", "nginx") && same_process("nginx", "nginx.EXE"));
        assert!(!same_process("nginx-debug", "nginx"));
        assert_eq!(bare("é.x"), "é.x");
        assert!(physical("eth0") && !physical("veth12ab") && !physical("lo"));
        assert!(same_mount("/data/", "/data") && !same_mount("/", "/data"));
    }
}
