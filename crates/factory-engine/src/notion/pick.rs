//! The pure rules that pick a card: setup problems, order and trust.

use factory_core::config::Config;
use factory_core::ids::normalize_notion_id;

use super::{OptionKind, Page, Schema};

/// What keeps the database from fitting the settings, one line each. Empty when it fits.
pub fn setup_problems(schema: &Schema, cfg: &Config) -> Vec<String> {
    let mut problems = Vec::new();
    // Each property with the types it may have and the options it must hold.
    let mut check = |name: &str, kinds: &[OptionKind], options: &[&str]| {
        let Some(property) = schema.properties.get(name) else {
            problems.push(format!("the database has no property \"{name}\""));
            return;
        };
        if !property.kind.is_some_and(|kind| kinds.contains(&kind)) {
            let wanted: Vec<String> = kinds
                .iter()
                .map(|kind| format!("a {}", kind.as_str()))
                .collect();
            let wanted = wanted.join(" or ");
            problems.push(format!("property \"{name}\" must be {wanted}"));
            return;
        }
        for option in options {
            if !property.options.iter().any(|o| o == option) {
                problems.push(format!("property \"{name}\" has no option \"{option}\""));
            }
        }
    };
    let app = cfg.notion_app.as_deref();
    check(
        &cfg.notion_app_property,
        &[OptionKind::Select],
        app.as_slice(),
    );
    check(
        &cfg.notion_status_property,
        &[OptionKind::Status, OptionKind::Select],
        &[
            &cfg.notion_status_ready,
            &cfg.notion_status_running,
            &cfg.notion_status_done,
            &cfg.notion_status_failed,
            &cfg.notion_status_backlog,
        ],
    );
    // A card with an unknown priority is only ranked last, so its options are not checked.
    if !cfg.notion_priority_property.is_empty() {
        check(&cfg.notion_priority_property, &[OptionKind::Select], &[]);
    }
    if cfg.notion_app.is_none() {
        problems.push("notion_app is not set".to_string());
    }
    problems
}

/// The cards that are ready for this project, first one first. Notion's filter also matches a
/// status group by name, so status and app are compared exactly here.
pub fn order_ready(pages: Vec<Page>, cfg: &Config) -> Vec<Page> {
    let choice = |page: &Page, property: &str, value: &str| {
        page.choices.get(property).is_some_and(|c| c == value)
    };
    let mut ready: Vec<Page> = pages
        .into_iter()
        .filter(|page| {
            !page.in_trash
                && choice(page, &cfg.notion_status_property, &cfg.notion_status_ready)
                && cfg
                    .notion_app
                    .as_deref()
                    .is_some_and(|app| choice(page, &cfg.notion_app_property, app))
        })
        .collect();
    // An empty priority property matches no choice, so every card gets the same rank.
    let rank = |page: &Page| {
        cfg.notion_priorities
            .iter()
            .position(|p| choice(page, &cfg.notion_priority_property, p))
            .unwrap_or(cfg.notion_priorities.len())
    };
    ready.sort_by(|a, b| (rank(a), &a.created_time, &a.id).cmp(&(rank(b), &b.created_time, &b.id)));
    ready
}

/// Whether the user who edited a card last is trusted. Dashes and case do not matter.
pub fn is_trusted(editor: &str, cfg: &Config) -> bool {
    normalize_notion_id(editor).is_some_and(|editor| {
        cfg.notion_trusted
            .iter()
            .any(|id| normalize_notion_id(id).as_ref() == Some(&editor))
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use factory_core::config::Config;

    use super::*;
    use crate::notion::{OptionKind, Page, PropertyInfo, Schema};

    const TRUSTED: &str = "6794760a1f1545cd9c650dfe42f5135a";

    fn cfg() -> Config {
        Config {
            notion_app: Some("rocket".to_string()),
            notion_trusted: vec![TRUSTED.to_string()],
            ..Config::default()
        }
    }

    fn page(id_end: &str, created: &str, priority: Option<&str>) -> Page {
        let mut choices = BTreeMap::from([
            ("Status".to_string(), "Ready".to_string()),
            ("App".to_string(), "rocket".to_string()),
        ]);
        if let Some(priority) = priority {
            choices.insert("Priority".to_string(), priority.to_string());
        }
        Page {
            id: format!("{}{id_end}", "a".repeat(30)),
            url: String::new(),
            title: "A card".to_string(),
            created_time: created.to_string(),
            last_edited_time: created.to_string(),
            last_edited_by: TRUSTED.to_string(),
            in_trash: false,
            choices,
        }
    }

    fn ends(pages: Vec<Page>, cfg: &Config) -> Vec<String> {
        order_ready(pages, cfg)
            .iter()
            .map(|p| p.id[30..].to_string())
            .collect()
    }

    fn property(kind: OptionKind, options: &[&str]) -> PropertyInfo {
        PropertyInfo {
            kind: Some(kind),
            options: options.iter().map(|o| o.to_string()).collect(),
        }
    }

    fn schema(status: OptionKind) -> Schema {
        let statuses = ["Backlog", "Ready", "Building", "Done", "Needs attention"];
        Schema {
            title_property: "Name".to_string(),
            properties: BTreeMap::from([
                (
                    "App".to_string(),
                    property(OptionKind::Select, &["rocket", "other"]),
                ),
                ("Status".to_string(), property(status, &statuses)),
                ("Priority".to_string(), property(OptionKind::Select, &[])),
            ]),
        }
    }

    #[test]
    fn pick_orders_by_priority_then_age() {
        let pages = vec![
            page("01", "2026-12-01T00:00:00.000Z", None),
            page("02", "2026-12-03T00:00:00.000Z", Some("P1")),
            page("03", "2026-12-02T00:00:00.000Z", Some("P1")),
            page("04", "2026-12-04T00:00:00.000Z", Some("P0")),
            page("05", "2026-11-01T00:00:00.000Z", Some("Later")),
        ];
        assert_eq!(ends(pages, &cfg()), ["04", "03", "02", "05", "01"]);
    }

    #[test]
    fn a_status_group_match_is_not_ready() {
        let at = "2026-12-01T00:00:00.000Z";
        let mut review = page("01", at, None);
        review
            .choices
            .insert("Status".to_string(), "Ready for review".to_string());
        let mut other_app = page("02", at, None);
        other_app
            .choices
            .insert("App".to_string(), "Rocket".to_string());
        let pages = vec![review, other_app, page("03", at, None)];
        assert_eq!(ends(pages, &cfg()), ["03"]);
        let no_app = Config::default();
        assert!(order_ready(vec![page("04", at, None)], &no_app).is_empty());
    }

    #[test]
    fn a_trashed_card_is_skipped() {
        let mut trashed = page("01", "2026-12-01T00:00:00.000Z", None);
        trashed.in_trash = true;
        assert!(order_ready(vec![trashed], &cfg()).is_empty());
    }

    #[test]
    fn an_empty_priority_property_turns_priorities_off() {
        let cfg = Config {
            notion_priority_property: String::new(),
            ..cfg()
        };
        let pages = vec![
            page("02", "2026-12-02T00:00:00.000Z", Some("P0")),
            page("03", "2026-12-01T00:00:00.000Z", None),
            page("01", "2026-12-02T00:00:00.000Z", None),
        ];
        assert_eq!(ends(pages, &cfg), ["03", "01", "02"]);
    }

    #[test]
    fn trust_ignores_dashes_and_case() {
        let dashed = Config {
            notion_trusted: vec!["6794760A-1F15-45CD-9C65-0DFE42F5135A".to_string()],
            ..cfg()
        };
        assert!(is_trusted(TRUSTED, &dashed));
        assert!(!is_trusted(&"b".repeat(32), &dashed));
        assert!(!is_trusted("", &dashed));
        assert!(!is_trusted(TRUSTED, &Config::default()));
    }

    #[test]
    fn setup_problems_name_what_is_missing() {
        let none: Vec<String> = Vec::new();
        for kind in [OptionKind::Select, OptionKind::Status] {
            assert_eq!(setup_problems(&schema(kind), &cfg()), none);
        }
        let problems = |change: &dyn Fn(&mut Schema)| {
            let mut schema = schema(OptionKind::Status);
            change(&mut schema);
            setup_problems(&schema, &cfg())
        };
        let drop_option = |schema: &mut Schema, name: &str, option: &str| {
            if let Some(property) = schema.properties.get_mut(name) {
                property.options.retain(|o| o != option);
            }
        };
        assert_eq!(
            problems(&|s| {
                s.properties.remove("App");
            }),
            ["the database has no property \"App\""]
        );
        assert_eq!(
            problems(&|s| {
                s.properties.insert(
                    "Status".to_string(),
                    PropertyInfo {
                        kind: None,
                        options: Vec::new(),
                    },
                );
            }),
            ["property \"Status\" must be a status or a select"]
        );
        assert_eq!(
            problems(&|s| drop_option(s, "Status", "Backlog")),
            ["property \"Status\" has no option \"Backlog\""]
        );
        assert_eq!(
            problems(&|s| drop_option(s, "App", "rocket")),
            ["property \"App\" has no option \"rocket\""]
        );
        assert_eq!(
            problems(&|s| {
                s.properties.remove("Priority");
            }),
            ["the database has no property \"Priority\""]
        );
        assert_eq!(
            problems(&|s| {
                s.properties
                    .insert("App".to_string(), property(OptionKind::Status, &["rocket"]));
            }),
            ["property \"App\" must be a select"]
        );
        let no_app = Config {
            notion_app: None,
            ..cfg()
        };
        assert_eq!(
            setup_problems(&schema(OptionKind::Status), &no_app),
            ["notion_app is not set"]
        );
        let no_priorities = Config {
            notion_priority_property: String::new(),
            ..cfg()
        };
        let mut without = schema(OptionKind::Status);
        without.properties.remove("Priority");
        assert_eq!(setup_problems(&without, &no_priorities), none);
    }
}
