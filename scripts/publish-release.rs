//! Run from a clean repository root on the signing machine.
use std::{env, path::PathBuf, process::Command};

fn run(program: &str, args: &[&str]) {
    let mut command = if cfg!(windows) && program == "npm" {
        let mut shell = Command::new("cmd.exe");
        shell.args(["/d", "/c", "npm"]);
        shell
    } else {
        Command::new(program)
    };
    let status = command.args(args).status().expect("could not launch release tool");
    assert!(status.success(), "{program} {args:?} failed with {status}");
}

fn git(args: &[&str]) -> String {
    let output = Command::new("git").args(args).output().expect("git required");
    assert!(output.status.success(), "git {args:?} failed");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn main() {
    let commit = env::args().nth(1).expect("pass the full release commit SHA");
    assert_eq!(git(&["rev-parse", "HEAD"]), commit);
    assert!(git(&["status", "--porcelain"]).is_empty(), "use a clean checkout");
    let version = include_str!("../src-tauri/Cargo.toml")
        .lines()
        .find_map(|line| line.strip_prefix("version = \""))
        .and_then(|value| value.strip_suffix('"'))
        .expect("expected package version");
    let tag = format!("v{version}");
    let key = env::var_os("TAURI_SIGNING_PRIVATE_KEY_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::home_dir().unwrap().join(".tauri/bunni/updater.key"));
    assert!(key.is_file(), "local Bunni updater key is missing");
    assert!(env::var_os("BUNNI_STAGED_RELEASE").is_none(), "unset BUNNI_STAGED_RELEASE");
    run("gh", &["auth", "status", "--hostname", "github.com"]);
    run("npm", &["ci"]);
    run("npm", &["test"]);
    run("npm", &["run", "test:rust"]);
    run("npm", &["exec", "--", "playwright", "install", "chromium"]);
    run("npm", &["run", "test:ui"]);
    run("npm", &["run", "test:browser"]);
    let mut build = vec!["run", "build", "--"];
    if !cfg!(windows) {
        build.extend(["--runner", "cargo-xwin", "--target", "x86_64-pc-windows-msvc"]);
    }
    build.push("--ci");
    run("npm", &build);
    assert_eq!(git(&["rev-parse", "HEAD"]), commit);
    assert!(git(&["status", "--porcelain", "--untracked-files=no"]).is_empty());
    run("npm", &["run", "release:prepare"]);
    let dir = format!("release/{tag}");
    let setup = format!("{dir}/Bunni-Setup-{version}-x64.exe");
    run("gh", &[
        "release", "create", &tag, "--repo", "Matei02355/bunni", "--target", &commit,
        "--title", &format!("Bunni {version} for Windows"), "--generate-notes", "--latest",
        &setup, &format!("{setup}.sig"), &format!("{dir}/Bunni-Extension-{version}.zip"),
        &format!("{dir}/latest.json"), &format!("{dir}/SHA256SUMS.txt"),
    ]);
    run("npm", &["run", "release:verify"]);
}
