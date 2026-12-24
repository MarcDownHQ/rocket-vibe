use std::collections::BTreeMap;

use rv_teams::marks::unescape;
use rv_teams::translate::{body, html_to_markdown};
use serde_json::json;

/// `[html, markdown]` pairs by what they show, read by both halves of the provider.
const CORPUS: &str = include_str!("html.json");

#[test]
fn teams_html_reads_as_the_corpus_says() {
    let corpus: BTreeMap<String, Vec<(String, String)>> = serde_json::from_str(CORPUS).unwrap();
    assert!(!corpus.is_empty());
    for (group, cases) in corpus {
        for (html, markdown) in cases {
            assert_eq!(html_to_markdown(&html), markdown, "{group}: {html}");
        }
    }
}

#[test]
fn a_plain_message_decodes_its_entities() {
    assert_eq!(body(&json!({"messagetype": "Text", "content": "caf&eacute;&nbsp;&#8230;"})).text, "café …");
}

#[test]
fn escapes_read_back_as_the_words_they_keep() {
    for (markdown, words) in [
        (r"\_\_init\_\_ 2\*3", "__init__ 2*3"),
        (r"`a\*b` C:\\_x C:\Users 1\. y", r"`a\*b` C:\_x C:\Users 1. y"),
        ("```\na\\*b\n```\n\\# x", "```\na\\*b\n```\n# x"),
    ] {
        assert_eq!(unescape(markdown), words);
    }
}
