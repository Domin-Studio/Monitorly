//! Packaging tool for plugin authors.
//!
//! ```text
//! cargo run -p monitorly-plugins --example pack -- keygen
//! cargo run -p monitorly-plugins --example pack -- build --dir my-plugin --wasm my_plugin.wasm --out dist
//! cargo run -p monitorly-plugins --example pack -- inspect dist/example.my-plugin-1.0.0.mplug
//! ```
//!
//! `build` and `sign` use the private key in MONITORLY_PLUGIN_SIGNING_KEY; without it, `build`
//! produces an unsigned package.

use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use clap::{Parser, Subcommand};
use monitorly_plugins::{
    Package, PackageContents, Trust,
    marketplace::{INDEX_FORMAT, Index, MarketplaceEntry, MarketplaceVersion},
    package::sha256_hex,
};

const KEY_ENV: &str = "MONITORLY_PLUGIN_SIGNING_KEY";

#[derive(Parser)]
#[command(name = "pack", about = "Build, sign and inspect Monitorly plugin packages")]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create an Ed25519 key pair
    Keygen,
    /// Create a package from a plugin directory (manifest.json, README.md, CHANGELOG.md, icon.svg)
    Build {
        #[arg(long)]
        dir: PathBuf,
        #[arg(long)]
        wasm: PathBuf,
        /// Output directory
        #[arg(long)]
        out: PathBuf,
    },
    /// Sign an existing package in place
    Sign { package: PathBuf },
    /// Check a package and print what it contains
    Inspect { package: PathBuf },
    /// Write or update a marketplace index from a directory of packages
    Index {
        #[arg(long)]
        packages: PathBuf,
        /// Index file; versions already listed in it are kept
        #[arg(long)]
        out: PathBuf,
        /// Where the package files will be downloaded from
        #[arg(long)]
        base_url: String,
        /// Mark plugins signed with this public key as verified
        #[arg(long)]
        trusted_key: Vec<String>,
    },
}

type Outcome<T = ()> = Result<T, Box<dyn Error>>;

fn main() -> Outcome {
    match Args::parse().command {
        Command::Keygen => {
            let (private, public) = monitorly_security::signature::generate_keypair();
            println!(
                "Private key (keep it secret, set it as {KEY_ENV}):\n{private}\n\nPublic key:\n{public}"
            );
            Ok(())
        }
        Command::Build { dir, wasm, out } => build(&dir, &wasm, &out),
        Command::Sign { package } => {
            let key = signing_key().ok_or_else(|| format!("set {KEY_ENV} to your private key"))?;
            fs::write(&package, Package::sign(&fs::read(&package)?, &key)?)?;
            println!("Signed {}", package.display());
            Ok(())
        }
        Command::Inspect { package } => inspect(&package),
        Command::Index { packages, out, base_url, trusted_key } => {
            index(&packages, &out, &base_url, trusted_key)
        }
    }
}

fn signing_key() -> Option<String> {
    std::env::var(KEY_ENV).ok().filter(|k| !k.trim().is_empty())
}

fn build(dir: &Path, wasm: &Path, out: &Path) -> Outcome {
    let need = |p: &Path| fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    let text = |name: &str| match fs::read_to_string(dir.join(name)) {
        // Line endings must not depend on the checkout, or signatures and checksums would.
        Ok(s) => Ok(Some(s.replace("\r\n", "\n"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{name}: {e}")),
    };
    let contents = PackageContents {
        manifest: text("manifest.json")?.ok_or("manifest.json is missing")?.into_bytes(),
        wasm: need(wasm)?,
        readme: text("README.md")?,
        changelog: text("CHANGELOG.md")?,
        icon: text("icon.svg")?,
    };
    let key = signing_key();
    let bytes = Package::build(&contents, key.as_deref())?;
    let m = Package::parse(&bytes)?.manifest;
    fs::create_dir_all(out)?;
    let file = out.join(format!("{}-{}.mplug", m.id, m.version));
    fs::write(&file, &bytes)?;
    let state = if key.is_some() { "signed" } else { "unsigned" };
    println!("{} ({} KiB, {state})", file.display(), bytes.len().div_ceil(1024));
    Ok(())
}

fn inspect(path: &Path) -> Outcome {
    let bytes = fs::read(path)?;
    let p = Package::parse(&bytes)?;
    let m = &p.manifest;
    println!("{} {} ({})\n{}\n", m.name, m.version, m.id, m.description);
    println!("sha256      {}", sha256_hex(&bytes));
    println!("signed by   {}", p.signer().unwrap_or("nobody"));
    println!("module      {} KiB", p.wasm.len().div_ceil(1024));
    println!("monitorly   {}, plugin API {}", m.min_monitorly, m.api_version);
    println!("\nProvides:");
    for c in &m.capabilities {
        println!("  {:<18} {}", c.method(), c.name());
    }
    println!("\nAsks for:");
    for q in p.permission_prompts() {
        println!("  {:<28} {}{}", q.id, q.title, if q.sensitive { " (sensitive)" } else { "" });
    }
    Ok(())
}

fn capability_kinds(p: &Package) -> Outcome<Vec<String>> {
    let mut kinds: Vec<String> = Vec::new();
    for c in &p.manifest.capabilities {
        let value = serde_json::to_value(c)?;
        let kind = value["type"].as_str().unwrap_or_default().to_owned();
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    Ok(kinds)
}

fn index(packages: &Path, out: &Path, base_url: &str, mut trusted: Vec<String>) -> Outcome {
    use base64::Engine;

    if let Some(key) = signing_key() {
        trusted.push(monitorly_security::signature::public_key(&key)?);
    }
    let mut index = match fs::read(out) {
        Ok(bytes) => Index::parse(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Index { format: INDEX_FORMAT, plugins: Vec::new() }
        }
        Err(e) => return Err(e.into()),
    };
    let today = monitorly_core::time::utc(monitorly_core::now_ms())
        .unwrap_or_default()
        .strftime("%Y-%m-%d")
        .to_string();
    let mut files: Vec<PathBuf> = fs::read_dir(packages)?
        .map(|e| e.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "mplug"))
        .collect();
    files.sort();
    for file in &files {
        let bytes = fs::read(file)?;
        let p = Package::parse(&bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        let m = &p.manifest;
        let name = file.file_name().and_then(|n| n.to_str()).ok_or("package file names must be UTF-8")?;
        let old = index.plugins.iter().position(|e| e.id == m.id).map(|i| index.plugins.remove(i));
        let mut versions = old.as_ref().map(|e| e.versions.clone()).unwrap_or_default();
        let published_at = versions.iter().find(|v| v.version == m.version).map(|v| v.published_at.clone());
        versions.retain(|v| v.version != m.version);
        versions.push(MarketplaceVersion {
            version: m.version.clone(),
            url: format!("{}/{name}", base_url.trim_end_matches('/')),
            sha256: sha256_hex(&bytes),
            size: Some(bytes.len() as u64),
            min_monitorly: m.min_monitorly.clone(),
            api_version: m.api_version,
            changelog: m.changelog.clone().unwrap_or_default(),
            published_at: published_at.unwrap_or_else(|| today.clone()),
            permissions: p.permission_prompts(),
            capabilities: capability_kinds(&p)?,
        });
        versions.sort_by(|a, b| b.version.cmp(&a.version));
        // Presentation follows the newest version, even when an older one is indexed again.
        let entry = match old {
            Some(old) if versions[0].version != m.version => MarketplaceEntry { versions, ..old },
            old => MarketplaceEntry {
                id: m.id.clone(),
                name: m.name.clone(),
                description: m.description.clone(),
                author: m.author.clone(),
                homepage: m.homepage.clone(),
                license: m.license.clone(),
                categories: m.categories.clone(),
                icon: p.icon.as_ref().map(|svg| {
                    let data = base64::engine::general_purpose::STANDARD.encode(svg);
                    format!("data:image/svg+xml;base64,{data}")
                }),
                screenshots: m.screenshots.clone(),
                verified: p.trust(&trusted) == Trust::Verified,
                downloads: old.and_then(|o| o.downloads),
                versions,
            },
        };
        index.plugins.push(entry);
    }
    index.plugins.sort_by_key(|p| p.name.to_lowercase());
    let json = serde_json::to_string_pretty(&index)? + "\n";
    // What we publish must be readable by the parser Monitorly uses, without dropped entries.
    if Index::parse(json.as_bytes())?.plugins.len() != index.plugins.len() {
        return Err("the index contains an entry Monitorly would reject".into());
    }
    fs::write(out, json)?;
    println!("{}: {} plugins", out.display(), index.plugins.len());
    Ok(())
}
