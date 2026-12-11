//! The library's own messages exist in `i18n/en-AU/storage.ftl`.

use fluent_syntax::ast::Entry;
use opal_library::FileProblem;

#[test]
fn storage_messages_exist() {
    let source = include_str!("../../../i18n/en-AU/storage.ftl");
    let resource = fluent_syntax::parser::parse(source).expect("storage.ftl parses");
    let ids: Vec<&str> = resource
        .body
        .iter()
        .filter_map(|entry| match entry {
            Entry::Message(message) => Some(message.id.name),
            _ => None,
        })
        .collect();
    assert_eq!(ids, [FileProblem::IO]);
    assert!(source.contains("{ $problem }"));
}
