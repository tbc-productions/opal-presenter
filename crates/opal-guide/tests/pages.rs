//! The guide's pages: every file is listed, every link leads somewhere, and
//! the words keep the house style (AGENTS.md).

use std::path::PathBuf;

use opal_guide::{PAGES, anchor, page};

fn guide_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/user-guide")
}

#[test]
fn every_markdown_file_is_a_page() {
    let mut files: Vec<String> = std::fs::read_dir(guide_dir())
        .unwrap()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".md").map(str::to_owned)
        })
        .collect();
    files.sort();
    let mut topics: Vec<String> = PAGES.iter().map(|p| p.topic.to_owned()).collect();
    topics.sort();
    assert_eq!(files, topics, "list each docs/user-guide page in PAGES");
    for page in PAGES {
        assert!(
            page.markdown.starts_with("# "),
            "{} starts with its # title",
            page.topic
        );
    }
}

/// The anchors a page's `##` and `###` headings get.
fn anchors(markdown: &str) -> Vec<String> {
    markdown
        .lines()
        .filter_map(|line| {
            line.strip_prefix("### ")
                .or_else(|| line.strip_prefix("## "))
                .map(anchor)
        })
        .collect()
}

/// Every `](target)` in the text.
fn links(markdown: &str) -> Vec<&str> {
    markdown
        .split("](")
        .skip(1)
        .filter_map(|rest| rest.split_once(')').map(|(target, _)| target))
        .collect()
}

#[test]
fn every_link_leads_to_a_page_and_heading() {
    let mut problems = Vec::new();
    for from in PAGES {
        for target in links(from.markdown) {
            if target.contains("://") {
                continue;
            }
            let (file, fragment) = target
                .split_once('#')
                .map_or((target, None), |(f, a)| (f, Some(a)));
            let to = if file.is_empty() {
                Some(from)
            } else {
                file.strip_suffix(".md").and_then(page)
            };
            let Some(to) = to else {
                problems.push(format!("{}: no page {target}", from.topic));
                continue;
            };
            if let Some(fragment) = fragment
                && !anchors(to.markdown).iter().any(|a| a == fragment)
            {
                problems.push(format!("{}: no heading for {target}", from.topic));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// American spellings and their Australian forms, matched as whole words.
const SPELLINGS: &[(&str, &str)] = &[
    ("color", "colour"),
    ("colors", "colours"),
    ("favorite", "favourite"),
    ("favorites", "favourites"),
    ("center", "centre"),
    ("gray", "grey"),
    ("organize", "organise"),
    ("recognize", "recognise"),
    ("customize", "customise"),
    ("canceled", "cancelled"),
    ("behavior", "behaviour"),
    ("catalog", "catalogue"),
    ("dialog", "dialogue or window"),
    ("license", "licence"),
    ("labeled", "labelled"),
    ("program", "app"),
    ("authorization", "authorisation"),
];

/// The prose of a page: everything outside code blocks and code spans.
fn prose(markdown: &str) -> Vec<(usize, String)> {
    let mut lines = Vec::new();
    let mut in_block = false;
    for (n, line) in markdown.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            in_block = !in_block;
            continue;
        }
        if in_block {
            continue;
        }
        let plain: String = line
            .split('`')
            .enumerate()
            .filter(|(i, _)| i % 2 == 0)
            .map(|(_, part)| part)
            .collect::<Vec<_>>()
            .join(" ");
        lines.push((n + 1, plain));
    }
    lines
}

#[test]
fn pages_keep_the_house_style() {
    let mut problems = Vec::new();
    for page in PAGES {
        for (n, line) in page.markdown.lines().enumerate() {
            if line.ends_with(' ') || line.ends_with('\t') {
                problems.push(format!("{}.md:{}: trailing space", page.topic, n + 1));
            }
        }
        for (n, line) in prose(page.markdown) {
            let at = format!("{}.md:{n}", page.topic);
            let chars: Vec<char> = line.chars().collect();
            if chars
                .windows(3)
                .any(|w| w[1] == '\'' && w[0].is_alphabetic() && w[2].is_alphabetic())
            {
                problems.push(format!("{at}: use ’ for apostrophes, not '"));
            }
            if line.contains("...") {
                problems.push(format!("{at}: use … rather than three full stops"));
            }
            let lower = line.to_lowercase();
            for word in lower.split(|c: char| !c.is_alphabetic()) {
                if word == "please" {
                    problems.push(format!("{at}: say what to do without “please”"));
                }
                if let Some((_, australian)) = SPELLINGS.iter().find(|(us, _)| *us == word) {
                    problems.push(format!("{at}: “{word}” is American; write “{australian}”"));
                }
            }
            // The guide is about Opal as it is: it never mentions earlier
            // apps' code, or Opal's own past.
            for phrase in ["python", "archive", "old app", "previous version"] {
                if lower.contains(phrase) {
                    problems.push(format!("{at}: leave out “{phrase}”"));
                }
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}
