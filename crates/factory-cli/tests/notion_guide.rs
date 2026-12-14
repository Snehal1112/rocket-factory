//! The Notion guide must cover the setup, and its settings example must load.

fn read(rel: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(rel)).expect(rel)
}

#[test]
fn the_notion_guide_covers_the_setup_and_the_card_template() {
    let guide = read("docs/guides/notion-intake.md");
    for needle in [
        "intake_source = \"notion\"",
        "notion_token_file",
        "chmod 600",
        "notion_data_source",
        "notion_app",
        "notion_trusted",
        "factory intake --check",
        "insert comments",
        "What:",
        "Why:",
        "Done when:",
        "Leave out:",
        "card-unsupported-content",
        "card-too-long",
        "already-built",
        "too-big",
        "unclear",
        "needs-decision",
        "nobody approves the spec or the plans before the build",
        "## What the token can reach",
        "the builder runs as your user and could read the token file",
        "share only the task database with the connection",
    ] {
        assert!(guide.contains(needle), "the guide lacks {needle:?}");
    }
    assert!(read("docs/README.md").contains("guides/notion-intake.md"));
    assert!(read("docs/superpowers/README.md").contains("2026-12-12-notion-intake-design.md"));
}

#[test]
fn the_toml_example_of_the_guide_is_valid() {
    let guide = read("docs/guides/notion-intake.md");
    let block = guide
        .split("```toml\n")
        .nth(1)
        .and_then(|r| r.split("```").next())
        .expect("toml block");
    let cfg = factory_core::Config::parse(block).expect("the example parses");
    assert!(cfg.intake && cfg.uses_notion());
}
