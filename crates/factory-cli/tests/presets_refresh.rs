use clap::Parser;
use factory_cli::{presets, Cli, Command};
use factory_core::{preset, Home};

fn run(home: &Home, args: &[&str]) -> String {
    let mut full = vec!["factory", "presets"];
    full.extend_from_slice(args);
    let cli = Cli::try_parse_from(full).expect("parse");
    match cli.command {
        Command::Presets { cmd } => presets::run(home, cmd).expect("run"),
        _ => unreachable!(),
    }
}

#[test]
fn the_command_reports_each_outcome_and_refused_paths() {
    let tmp = tempfile::tempdir().expect("tmp");
    let home = Home::at(tmp.path().join("home"));
    preset::seed(&home.presets_dir()).expect("seed");
    let edited = home.presets_dir().join("rust/config.toml");
    std::fs::write(&edited, "# mine\n").expect("edit");
    let removed = home.presets_dir().join("go/agents/factory-kb-refresher.md");
    std::fs::remove_file(&removed).expect("rm");

    let out = run(&home, &["refresh"]);
    assert!(
        out.contains(&format!("written: {}", removed.display())),
        "{out}"
    );
    assert!(
        out.contains(&format!("refused: {}", edited.display())),
        "{out}"
    );
    assert!(out.contains("unchanged: "), "{out}");
    assert!(
        out.contains("1 written, 0 updated, 40 unchanged, 1 refused"),
        "{out}"
    );
    assert!(out.contains("--force"), "{out}");
    assert_eq!(std::fs::read_to_string(&edited).expect("read"), "# mine\n");

    let out = run(&home, &["refresh", "--force"]);
    assert!(
        out.contains(&format!("updated: {}", edited.display())),
        "{out}"
    );
    assert!(out.contains("0 refused"), "{out}");
    assert!(!out.contains("--force"), "{out}");
}

#[test]
fn refresh_output_matches_the_golden_text() {
    let tmp = tempfile::tempdir().expect("tmp");
    let home = Home::at(tmp.path().join("home"));
    preset::seed(&home.presets_dir()).expect("seed");
    std::fs::write(home.presets_dir().join("rust/config.toml"), "# mine\n").expect("edit");
    std::fs::remove_file(home.presets_dir().join("go/agents/factory-kb-refresher.md")).expect("rm");
    let p = |rel: &str| home.presets_dir().join(rel).display().to_string();
    let mut expected = vec![format!(
        "written: {}",
        p("go/agents/factory-kb-refresher.md")
    )];
    for rel in [
        "rust/agents/factory-builder.md",
        "rust/agents/factory-code-reviewer.md",
        "rust/agents/factory-intake-drafter.md",
        "rust/agents/factory-kb-refresher.md",
        "rust/agents/factory-security-reviewer.md",
        "rust/agents/factory-spec-reviewer.md",
        "go/config.toml",
        "go/agents/factory-builder.md",
        "go/agents/factory-code-reviewer.md",
        "go/agents/factory-intake-drafter.md",
        "go/agents/factory-security-reviewer.md",
        "go/agents/factory-spec-reviewer.md",
        "ruby/config.toml",
        "ruby/agents/factory-builder.md",
        "ruby/agents/factory-code-reviewer.md",
        "ruby/agents/factory-intake-drafter.md",
        "ruby/agents/factory-kb-refresher.md",
        "ruby/agents/factory-security-reviewer.md",
        "ruby/agents/factory-spec-reviewer.md",
        "csharp/config.toml",
        "csharp/agents/factory-builder.md",
        "csharp/agents/factory-code-reviewer.md",
        "csharp/agents/factory-intake-drafter.md",
        "csharp/agents/factory-kb-refresher.md",
        "csharp/agents/factory-security-reviewer.md",
        "csharp/agents/factory-spec-reviewer.md",
        "node/config.toml",
        "node/agents/factory-builder.md",
        "node/agents/factory-code-reviewer.md",
        "node/agents/factory-intake-drafter.md",
        "node/agents/factory-kb-refresher.md",
        "node/agents/factory-security-reviewer.md",
        "node/agents/factory-spec-reviewer.md",
        "python/config.toml",
        "python/agents/factory-builder.md",
        "python/agents/factory-code-reviewer.md",
        "python/agents/factory-intake-drafter.md",
        "python/agents/factory-kb-refresher.md",
        "python/agents/factory-security-reviewer.md",
        "python/agents/factory-spec-reviewer.md",
    ] {
        expected.push(format!("unchanged: {}", p(rel)));
    }
    expected.push(format!("refused: {}", p("rust/config.toml")));
    expected.push("1 written, 0 updated, 40 unchanged, 1 refused".to_string());
    expected.push(
        "refused files differ from every known text, use --force to overwrite them".to_string(),
    );
    assert_eq!(run(&home, &["refresh"]), expected.join("\n"));
}

#[test]
fn the_refresh_output_is_byte_identical() {
    let tmp = tempfile::tempdir().expect("tmp");
    let home = Home::at(tmp.path().join("home"));
    preset::seed(&home.presets_dir()).expect("seed");
    let p = home.presets_dir();
    std::fs::write(p.join("rust/config.toml"), "# mine\n").expect("edit");
    std::fs::remove_file(p.join("go/agents/factory-kb-refresher.md")).expect("rm");
    let agents = [
        "factory-builder.md",
        "factory-code-reviewer.md",
        "factory-intake-drafter.md",
        "factory-kb-refresher.md",
        "factory-security-reviewer.md",
        "factory-spec-reviewer.md",
    ];
    let mut expected = vec![format!(
        "written: {}",
        p.join("go/agents/factory-kb-refresher.md").display()
    )];
    for a in agents {
        expected.push(format!(
            "unchanged: {}",
            p.join("rust/agents").join(a).display()
        ));
    }
    expected.push(format!("unchanged: {}", p.join("go/config.toml").display()));
    for a in agents.iter().filter(|a| **a != "factory-kb-refresher.md") {
        expected.push(format!(
            "unchanged: {}",
            p.join("go/agents").join(a).display()
        ));
    }
    for name in ["ruby", "csharp", "node", "python"] {
        expected.push(format!(
            "unchanged: {}",
            p.join(name).join("config.toml").display()
        ));
        for a in agents {
            expected.push(format!(
                "unchanged: {}",
                p.join(name).join("agents").join(a).display()
            ));
        }
    }
    expected.push(format!("refused: {}", p.join("rust/config.toml").display()));
    expected.push("1 written, 0 updated, 40 unchanged, 1 refused".to_string());
    expected.push(
        "refused files differ from every known text, use --force to overwrite them".to_string(),
    );
    assert_eq!(run(&home, &["refresh"]), expected.join("\n"));
}

/// A source folder whose rust config is newer than the text built into the binary.
fn stale_source(tmp: &std::path::Path) -> std::path::PathBuf {
    let source = tmp.join("src");
    preset::seed(&source).expect("seed");
    std::fs::write(source.join("rust/config.toml"), "# newer\n").expect("edit");
    source
}

#[test]
fn a_stale_build_refuses_and_writes_nothing() {
    let tmp = tempfile::tempdir().expect("tmp");
    let home = Home::at(tmp.path().join("home"));
    let source = stale_source(tmp.path());
    let err = presets::refresh_from(&home, false, false, &source).expect_err("stale");
    let text = err.to_string();
    assert!(text.contains("this build is older"), "{text}");
    assert!(text.contains("--allow-stale"), "{text}");
    assert!(text.contains("rust/config.toml"), "{text}");
    assert!(text.contains("1 files differ"), "{text}");
    assert!(
        text.contains(&source.display().to_string()),
        "names the source: {text}"
    );
    assert!(!home.presets_dir().exists(), "nothing is written");
}

#[test]
fn allow_stale_refreshes_anyway() {
    let tmp = tempfile::tempdir().expect("tmp");
    let home = Home::at(tmp.path().join("home"));
    let source = stale_source(tmp.path());
    presets::refresh_from(&home, false, true, &source).expect("allowed");
    assert!(home.presets_dir().exists());
}

#[test]
fn force_does_not_allow_a_stale_build() {
    let tmp = tempfile::tempdir().expect("tmp");
    let home = Home::at(tmp.path().join("home"));
    let source = stale_source(tmp.path());
    let err = presets::refresh_from(&home, true, false, &source).expect_err("stale");
    assert!(err.to_string().contains("this build is older"), "{err}");
}

#[test]
fn a_missing_source_folder_refreshes_as_before() {
    let tmp = tempfile::tempdir().expect("tmp");
    let home = Home::at(tmp.path().join("home"));
    presets::refresh_from(&home, false, false, &tmp.path().join("nope")).expect("refresh");
    assert!(home.presets_dir().exists());
}

#[test]
fn refresh_adds_the_python_preset_to_an_older_home() {
    let tmp = tempfile::tempdir().expect("tmp");
    let home = Home::at(tmp.path().join("home"));
    preset::seed(&home.presets_dir()).expect("seed");
    let python = home.presets_dir().join("python");
    std::fs::remove_dir_all(&python).expect("rm");

    let out = run(&home, &["refresh"]);
    for rel in [
        "config.toml",
        "agents/factory-builder.md",
        "agents/factory-code-reviewer.md",
        "agents/factory-intake-drafter.md",
        "agents/factory-kb-refresher.md",
        "agents/factory-security-reviewer.md",
        "agents/factory-spec-reviewer.md",
    ] {
        let line = format!("written: {}", python.join(rel).display());
        assert!(out.contains(&line), "{rel}: {out}");
    }
    assert!(
        out.contains("7 written, 0 updated, 35 unchanged, 0 refused"),
        "{out}"
    );
}
