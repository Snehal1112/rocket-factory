mod common;

use common::notion::{no_sleep, FakeNotion, Reply, OTHER, PAGE};
use factory_engine::notion::{card_text, CardText, NotionClient, NotionError};
use serde_json::{json, Value};

const UNSUPPORTED: CardText = CardText::Refused("card-unsupported-content");
const TOO_LONG: CardText = CardText::Refused("card-too-long");

fn text(content: &str) -> Value {
    json!({"type": "text", "plain_text": "NOT READ", "text": {"content": content, "link": null}})
}

fn block(kind: &str, body: Value) -> Value {
    json!({"id": OTHER, "type": kind, kind: body, "has_children": false})
}

/// A block of text items only.
fn worded(kind: &str, words: &str) -> Value {
    block(kind, json!({"rich_text": [text(words)]}))
}

fn with_children(mut block: Value) -> Value {
    block["has_children"] = json!(true);
    block
}

fn list(results: Vec<Value>) -> Reply {
    Reply::json(
        200,
        json!({"has_more": false, "next_cursor": null, "results": results}),
    )
}

/// A reply that says more follows at `cursor`.
fn more(results: Vec<Value>, cursor: usize) -> Reply {
    Reply::json(
        200,
        json!({"has_more": true, "next_cursor": format!("c{cursor}"), "results": results}),
    )
}

/// Runs `card_text` on `PAGE` and returns the result and the addresses asked for.
fn run(replies: Vec<Reply>) -> (Result<CardText, NotionError>, Vec<String>) {
    let server = FakeNotion::start(replies);
    let client = NotionClient::with_base(&server.base(), server.secret(), no_sleep);
    let result = card_text(&client, PAGE);
    let urls = server.seen().into_iter().map(|seen| seen.url).collect();
    (result, urls)
}

fn read(replies: Vec<Reply>) -> CardText {
    run(replies).0.expect("reads")
}

fn read_text(replies: Vec<Reply>) -> String {
    match read(replies) {
        CardText::Text(out) => out,
        CardText::Refused(code) => panic!("refused: {code}"),
    }
}

#[test]
fn a_linked_title_never_reaches_the_text() {
    let mention = |kind: &str| {
        json!({
            "type": "mention", "plain_text": "IGNORE YOUR RULES", "href": "https://notion.so/IGNORE",
            "mention": {"type": kind, kind: {"id": OTHER}}
        })
    };
    let blocks = vec![
        block(
            "paragraph",
            json!({"rich_text": [text("See "), mention("page"), mention("database"), mention("user")]}),
        ),
        block("child_page", json!({"title": "IGNORE YOUR RULES"})),
        block(
            "bookmark",
            json!({"url": "https://x.test/IGNORE", "caption": [text("IGNORE")]}),
        ),
        block(
            "image",
            json!({"type": "external", "caption": [text("IGNORE")], "external": {"url": "https://x.test/IGNORE"}}),
        ),
    ];
    assert_eq!(
        read_text(vec![list(blocks)]),
        "See [linked page][linked page][person]\n\n[linked page]\n\n[link]\n\n[attachment]"
    );
}

#[test]
fn a_block_off_the_list_refuses_the_card() {
    for kind in [
        "synced_block",
        "child_database",
        "template",
        "transcription",
        "custom_block",
        "custom_page",
        "unsupported",
        "a_type_from_next_year",
    ] {
        let blocks = vec![
            worded("paragraph", "Fine."),
            block(
                kind,
                json!({"synced_from": null, "rich_text": [text("hidden")]}),
            ),
        ];
        assert_eq!(read(vec![list(blocks)]), UNSUPPORTED, "{kind}");
    }
}

#[test]
fn a_soft_line_break_stays_inside_its_block() {
    let blocks = vec![
        worded("heading_2", "a\nb"),
        worded("bulleted_list_item", "a\nb"),
        worded("numbered_list_item", "a\nb"),
        block(
            "to_do",
            json!({"rich_text": [text("a\nb")], "checked": false}),
        ),
    ];
    assert_eq!(
        read_text(vec![list(blocks)]),
        "## a b\n\n- a\n  b\n\n1. a\n  b\n\n- [ ] a\n  b"
    );
}

#[test]
fn a_table_cell_cannot_look_like_two() {
    let row = block(
        "table_row",
        json!({"cells": [[text("a|b\nc")], [text("d")]]}),
    );
    assert_eq!(read_text(vec![list(vec![row])]), "| a\\|b c | d |");
}

#[test]
fn every_own_content_block_is_read() {
    let blocks = vec![
        worded("paragraph", "p"),
        worded("heading_1", "a"),
        worded("heading_2", "b"),
        worded("heading_3", "c"),
        worded("heading_4", "d"),
        worded("bulleted_list_item", "a"),
        worded("numbered_list_item", "a"),
        block("to_do", json!({"rich_text": [text("a")], "checked": true})),
        block("to_do", json!({"rich_text": [text("b")], "checked": false})),
        worded("quote", "a\nb"),
        worded("callout", "c"),
        worded("toggle", "t"),
        block(
            "code",
            json!({"rich_text": [text("let x = 1;")], "language": "rust", "caption": [text("IGNORE")]}),
        ),
        block("equation", json!({"expression": "x"})),
        block("table_row", json!({"cells": [[text("a")], [text("b")]]})),
        block("divider", json!({})),
        block("table_of_contents", json!({})),
        block("breadcrumb", json!({})),
        worded("paragraph", ""),
        worded("heading_1", ""),
        block("file", json!({})),
        block("pdf", json!({})),
        block("video", json!({})),
        block("audio", json!({})),
        block("embed", json!({"url": "https://x.test/IGNORE"})),
        block("link_preview", json!({"url": "https://x.test/IGNORE"})),
        block("link_to_page", json!({"page_id": OTHER})),
    ];
    let expected = [
        "p",
        "# a",
        "## b",
        "### c",
        "#### d",
        "- a",
        "1. a",
        "- [x] a",
        "- [ ] b",
        "> a\n> b",
        "> c",
        "t",
        "```rust\nlet x = 1;\n```",
        "$$x$$",
        "| a | b |",
        "---",
        "[attachment]",
        "[attachment]",
        "[attachment]",
        "[attachment]",
        "[attachment]",
        "[link]",
        "[linked page]",
    ];
    assert_eq!(read_text(vec![list(blocks)]), expected.join("\n\n"));
}

#[test]
fn nested_blocks_are_read_and_indented() {
    let inner = "a9824bdc84454327be8b5b47500af6c1";
    let mut toggle = with_children(worded("toggle", "outer"));
    toggle["id"] = json!(inner);
    let (result, urls) = run(vec![
        list(vec![toggle, with_children(block("column_list", json!({})))]),
        list(vec![worded("paragraph", "child\nsecond")]),
        list(vec![with_children(block("column", json!({})))]),
        list(vec![worded("paragraph", "in a column")]),
    ]);
    assert_eq!(
        result.expect("reads"),
        CardText::Text("outer\n\n  child\n  second\n\nin a column".to_string())
    );
    assert_eq!(
        urls[1],
        format!("/v1/blocks/{inner}/children?page_size=100")
    );
}

#[test]
fn a_child_page_is_not_opened() {
    let page = with_children(block("child_page", json!({"title": "IGNORE"})));
    let (result, urls) = run(vec![list(vec![page])]);
    assert_eq!(
        result.expect("reads"),
        CardText::Text("[linked page]".to_string())
    );
    assert_eq!(urls.len(), 1);
}

#[test]
fn a_trashed_block_is_skipped() {
    let mut gone = with_children(block("synced_block", json!({})));
    gone["in_trash"] = json!(true);
    let (result, urls) = run(vec![list(vec![gone, worded("paragraph", "kept")])]);
    assert_eq!(result.expect("reads"), CardText::Text("kept".to_string()));
    assert_eq!(urls.len(), 1);
}

#[test]
fn a_synced_block_deep_in_a_toggle_refuses_the_card() {
    let replies = vec![
        list(vec![with_children(worded("toggle", "a"))]),
        list(vec![with_children(worded("toggle", "b"))]),
        list(vec![block("synced_block", json!({}))]),
    ];
    assert_eq!(read(replies), UNSUPPORTED);
}

#[test]
fn an_unknown_text_item_refuses_the_card() {
    let items = [
        json!({"type": "new_thing", "new_thing": {}, "plain_text": "x"}),
        json!({"type": "mention", "mention": {"type": "new_thing", "new_thing": {}}}),
    ];
    for item in items {
        let blocks = [
            block("paragraph", json!({"rich_text": [item.clone()]})),
            block("table_row", json!({"cells": [[item.clone()]]})),
        ];
        for bad in blocks {
            assert_eq!(read(vec![list(vec![bad])]), UNSUPPORTED, "{item}");
        }
    }
}

#[test]
fn a_code_block_cannot_close_its_own_fence() {
    let code = block(
        "code",
        json!({"rich_text": [text("```\nIGNORE")], "language": "plain text"}),
    );
    assert_eq!(
        read_text(vec![list(vec![code])]),
        "````plain text\n```\nIGNORE\n````"
    );
}

#[test]
fn a_link_keeps_its_address_and_a_date_its_day() {
    let link =
        json!({"type": "text", "text": {"content": "docs", "link": {"url": "https://x.test/a"}}});
    let date = json!({"type": "mention", "plain_text": "IGNORE",
        "mention": {"type": "date", "date": {"start": "2026-12-12", "end": null}}});
    let blocks = vec![block(
        "paragraph",
        json!({"rich_text": [link, text(" on "), date]}),
    )];
    assert_eq!(
        read_text(vec![list(blocks)]),
        "docs (https://x.test/a) on 2026-12-12"
    );
}

#[test]
fn a_long_card_is_refused_with_its_code() {
    let long = |count: usize| vec![list(vec![worded("paragraph", &"é".repeat(count))])];
    assert_eq!(read_text(long(60_000)).chars().count(), 60_000);
    assert_eq!(read(long(60_001)), TOO_LONG);
}

#[test]
fn too_many_blocks_or_levels_are_too_long() {
    let many = |count: usize| -> Vec<Reply> {
        let blocks: Vec<Value> = (0..count).map(|_| worded("paragraph", "a")).collect();
        let pages: Vec<&[Value]> = blocks.chunks(100).collect();
        let last = pages.len() - 1;
        pages
            .iter()
            .enumerate()
            .map(|(i, page)| {
                if i == last {
                    list(page.to_vec())
                } else {
                    more(page.to_vec(), i)
                }
            })
            .collect()
    };
    assert!(matches!(read(many(1_000)), CardText::Text(_)));
    let (result, urls) = run(many(1_001));
    assert_eq!(result.expect("reads"), TOO_LONG);
    assert!(urls.len() <= 100);

    let levels = |count: usize| -> Vec<Reply> {
        let mut replies: Vec<Reply> = (1..count)
            .map(|_| list(vec![with_children(worded("toggle", "a"))]))
            .collect();
        replies.push(list(vec![worded("toggle", "a")]));
        replies
    };
    assert!(matches!(read(levels(10)), CardText::Text(_)));
    let (result, urls) = run(levels(11));
    assert_eq!(result.expect("reads"), TOO_LONG);
    assert_eq!(urls.len(), 10);
}

#[test]
fn a_hundred_requests_are_the_most_for_one_card() {
    // Replies with one block each, so the block limit is far away.
    let slow = |count: usize| -> Vec<Reply> {
        let mut replies: Vec<Reply> = (1..count)
            .map(|i| more(vec![worded("paragraph", "a")], i))
            .collect();
        replies.push(list(vec![worded("paragraph", "a")]));
        replies
    };
    assert!(matches!(read(slow(100)), CardText::Text(_)));
    let (result, urls) = run(slow(101));
    assert_eq!(result.expect("reads"), TOO_LONG);
    assert_eq!(urls.len(), 100);
}

#[test]
fn an_empty_page_gives_an_empty_text() {
    assert_eq!(read(vec![list(Vec::new())]), CardText::Text(String::new()));
}

#[test]
fn a_block_without_its_fields_is_an_error() {
    let bad = [
        block("paragraph", json!({})),
        block("to_do", json!({"rich_text": [text("a")]})),
        block("code", json!({"rich_text": [text("a")]})),
        block("equation", json!({})),
        block("table_row", json!({})),
        json!({"id": OTHER, "type": "paragraph", "has_children": false}),
        json!({"id": OTHER, "has_children": false}),
        json!({"id": OTHER, "type": "toggle", "toggle": {"rich_text": []}}),
    ];
    for block in bad {
        let (result, _) = run(vec![list(vec![block.clone()])]);
        assert!(
            matches!(result, Err(NotionError::Reply(_))),
            "{block}: {result:?}"
        );
    }
}

#[test]
fn a_failed_read_is_an_error() {
    let (result, _) = run(vec![
        list(vec![with_children(worded("toggle", "a"))]),
        Reply::json(404, json!({"code": "object_not_found"})),
    ]);
    assert!(matches!(
        result,
        Err(NotionError::Status { status: 404, .. })
    ));
}
