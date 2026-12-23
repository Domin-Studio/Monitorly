//! The installer embeds the unit files, so that it works as a single download.

#[test]
fn installer_trusts_the_same_release_key() {
    let script = include_str!("../../../deployment/agent/install-agent.sh");
    let key = monitorly_agent::update::release_key().unwrap_or_default();
    assert!(
        script.contains(&format!("\nRELEASE_KEY=\"{key}\"")),
        "copy release-key.pub into install-agent.sh"
    );
}

#[test]
fn installer_contains_the_current_unit_files() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../deployment/agent/");
    let read = |n: &str| std::fs::read_to_string(format!("{dir}{n}")).unwrap().replace("\r\n", "\n");
    let script = read("install-agent.sh");
    for unit in ["monitorly-agent.service", "monitorly-agent-update.service", "monitorly-agent-update.timer"]
    {
        let embedded = format!("cat >\"$UNIT_DIR/{unit}\" <<'EOF'\n{}EOF\n", read(unit));
        assert!(script.contains(&embedded), "{unit} differs from the copy in install-agent.sh");
    }
}
