//! `ProcessFactoryCli` runs a child process. It lives in its own test binary, because a fork inside the
//! library tests could briefly hold the instance lock file of a parallel test.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use factory_supervisor::{CliSpawnError, FactoryCli, ProcessFactoryCli};

// A child forked by a parallel test keeps a script's write handle open until it execs.
// Running that script then fails with "Text file busy", so the tests take turns.
fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

fn script(dir: &std::path::Path, body: &str) -> PathBuf {
    let path = dir.join("factory");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("script");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    path
}

#[test]
fn arguments_stay_separate_and_the_home_is_passed() {
    let _serial = serial();
    let t = tempfile::tempdir().expect("tempdir");
    let bin = script(t.path(), "echo \"home=$FACTORY_HOME\"; for a in \"$@\"; do echo \"[$a]\"; done; echo oops >&2; exit 3");
    let cli = ProcessFactoryCli::new(bin, PathBuf::from("/some/home"));
    let args = vec![
        "rework".to_string(),
        "001".to_string(),
        "a b; echo $HOME\nsecond".to_string(),
    ];
    let out = cli.run("proj", &args).expect("run");
    assert_eq!(out.code, 3);
    assert_eq!(out.stderr.trim(), "oops");
    assert!(
        out.stdout.starts_with(
            "home=/some/home\n[--project]\n[proj]\n[rework]\n[001]\n[a b; echo $HOME\n"
        ),
        "{}",
        out.stdout
    );
}

#[test]
fn a_missing_binary_is_a_start_error() {
    let _serial = serial();
    let cli = ProcessFactoryCli::new(PathBuf::from("/nonexistent/factory"), PathBuf::from("/h"));
    assert!(matches!(
        cli.run("p", &[]),
        Err(CliSpawnError::Start { .. })
    ));
}

#[test]
fn run_with_timeout_stops_the_child_at_its_own_limit() {
    let _serial = serial();
    let t = tempfile::tempdir().expect("tempdir");
    let bin = script(t.path(), "sleep 5");
    let cli = ProcessFactoryCli::new(bin, PathBuf::from("/h"));
    let began = std::time::Instant::now();
    let r = cli.run_with_timeout("p", &[], std::time::Duration::from_secs(1));
    assert!(matches!(r, Err(CliSpawnError::Timeout(1))), "{r:?}");
    assert!(began.elapsed() < std::time::Duration::from_secs(4));
}
