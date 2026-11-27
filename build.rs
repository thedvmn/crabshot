use std::{
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

/// Stamps the binary with a build number (UTC build time) and, when available, the commit.
fn main() {
    let seconds = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64)
        });
    let build = chrono::DateTime::from_timestamp(seconds, 0)
        .unwrap_or_default()
        .format("%Y%m%d.%H%M");
    println!("cargo:rustc-env=CRABSHOT_BUILD={build}");

    let commit = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .and_then(|out| String::from_utf8(out.stdout).ok());
    if let Some(commit) = commit {
        println!("cargo:rustc-env=CRABSHOT_COMMIT={}", commit.trim());
    }

    for path in ["build.rs", "Cargo.toml", "src", "crates", ".git/HEAD"] {
        println!("cargo:rerun-if-changed={path}");
    }
}
