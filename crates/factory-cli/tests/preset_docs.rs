//! Every doc that lists the presets must name each built-in one.

use factory_core::preset::PRESET_NAMES;

#[test]
fn the_docs_name_every_preset() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for file in [
        "README.md",
        "docs/reference/project-toml-reference.md",
        "docs/reference/projects-and-supervisor.md",
        "docs/guides/getting-started.md",
        "docs/guides/factory-user-guide.md",
        "journeybook/src/data/reference.ts",
    ] {
        let text = std::fs::read_to_string(root.join(file)).expect(file);
        for name in PRESET_NAMES {
            assert!(text.contains(name), "{file} does not name {name}");
        }
    }
}
