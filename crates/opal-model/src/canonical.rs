//! The canonical JSON form of Opal files.
//!
//! Every file Opal writes goes through [`to_canonical`], so the same content
//! always gives the same bytes and diffs show only what changed. The rules
//! are recorded in the format specification:
//!
//! - UTF-8 without a byte-order mark, `\n` line endings, and a newline after
//!   the closing brace.
//! - Two-space indentation. Objects and arrays are written one member per
//!   line, with `": "` between a key and its value, except:
//!   - empty objects and arrays are written `{}` and `[]`;
//!   - an object inside an array whose values are all scalars (a run, an
//!     author, a field definition without choices) is written on one line:
//!     `{"text": "now", "i": true}`;
//!   - an array inside an array whose members are all such one-line objects
//!     (a lyric line made of runs) is written on one line too.
//!
//!   So each lyric line of a slide is on a line of its own.
//! - Known keys are written in the order the specification lists them.
//!   Keys Opal does not know are written after them, in code point order, at
//!   every depth. Maps keyed by data (metadata, translations, overrides,
//!   style fallbacks) are in code point order too.
//! - Strings escape only `"`, `\` and control characters; everything else is
//!   written as UTF-8.
//! - Numbers are written in the shortest form that reads back as the same
//!   value. Whole numbers have no decimal point (`1`, not `1.0`); very large
//!   or small ones use an exponent (`1e+300`).
//!
//! Key order comes from the order serde writes struct fields (declaration
//! order, then flattened unknown fields from a sorted map). This module only
//! lays out what it is given; it never reorders.

use std::fmt::Write as _;

use serde::Serialize;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};

/// A JSON value that keeps object keys in the order they were read.
#[derive(Debug, Clone, PartialEq)]
enum Node {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(String),
    Array(Vec<Node>),
    Object(Vec<(String, Node)>),
}

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NodeVisitor;

        impl<'de> Visitor<'de> for NodeVisitor {
            type Value = Node;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("any JSON value")
            }
            fn visit_unit<E>(self) -> Result<Node, E> {
                Ok(Node::Null)
            }
            fn visit_bool<E>(self, v: bool) -> Result<Node, E> {
                Ok(Node::Bool(v))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Node, E> {
                Ok(Node::Number(v.into()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Node, E> {
                Ok(Node::Number(v.into()))
            }
            fn visit_f64<E: de::Error>(self, v: f64) -> Result<Node, E> {
                serde_json::Number::from_f64(v)
                    .map(Node::Number)
                    .ok_or_else(|| E::custom("numbers must be finite"))
            }
            fn visit_str<E>(self, v: &str) -> Result<Node, E> {
                Ok(Node::String(v.to_owned()))
            }
            fn visit_string<E>(self, v: String) -> Result<Node, E> {
                Ok(Node::String(v))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Node, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Node::Array(items))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Node, A::Error> {
                let mut entries = Vec::new();
                while let Some((key, value)) = map.next_entry()? {
                    entries.push((key, value));
                }
                Ok(Node::Object(entries))
            }
        }

        deserializer.deserialize_any(NodeVisitor)
    }
}

impl Node {
    const fn is_scalar(&self) -> bool {
        !matches!(self, Self::Array(_) | Self::Object(_))
    }

    /// A non-empty object of scalars, written on one line inside an array.
    fn is_flat_object(&self) -> bool {
        matches!(self, Self::Object(entries) if !entries.is_empty() && entries.iter().all(|(_, v)| v.is_scalar()))
    }

    /// Whether this value, as a member of an array, goes on one line.
    fn inline_in_array(&self) -> bool {
        match self {
            Self::Object(_) => self.is_flat_object(),
            Self::Array(items) => !items.is_empty() && items.iter().all(Self::is_flat_object),
            _ => true,
        }
    }
}

/// Serialises `value` in Opal's canonical form.
///
/// # Panics
///
/// If `value`'s `Serialize` implementation fails or writes a map with keys
/// that are not strings. Opal's model types never do.
#[must_use]
pub fn to_canonical<T: Serialize + ?Sized>(value: &T) -> String {
    // serde_json writes struct fields in declaration order; reading the
    // compact text back into `Node` keeps that order for the layout pass.
    let compact = serde_json::to_vec(value).expect("Opal's model types always serialise");
    let node: Node = serde_json::from_slice(&compact).expect("serde_json reads its own output");
    let mut out = String::with_capacity(compact.len() * 2);
    write_value(&mut out, &node, 0, false);
    out.push('\n');
    out
}

/// Rewrites any JSON text in canonical layout, keeping its key order. For
/// tools that tidy files they cannot model; Opal's own types use
/// [`to_canonical`].
pub fn reformat(json: &str) -> Result<String, serde_json::Error> {
    let node: Node = serde_json::from_str(json)?;
    let mut out = String::with_capacity(json.len());
    write_value(&mut out, &node, 0, false);
    out.push('\n');
    Ok(out)
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

fn write_string(out: &mut String, text: &str) {
    out.push_str(&serde_json::to_string(text).expect("strings always serialise"));
}

fn write_number(out: &mut String, number: &serde_json::Number) {
    // Integers above 2^53 cannot all be told apart as f64, so only smaller
    // whole floats are written without their decimal point.
    const EXACT: f64 = 9_007_199_254_740_992.0;
    if number.is_f64()
        && let Some(value) = number.as_f64()
        && value.fract() == 0.0
        && value.abs() < EXACT
    {
        #[allow(clippy::cast_possible_truncation)] // whole and below 2^53
        let whole = value as i64;
        let _ = write!(out, "{whole}");
        return;
    }
    let _ = write!(out, "{number}");
}

fn write_inline(out: &mut String, node: &Node) {
    match node {
        Node::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write_inline(out, item);
            }
            out.push(']');
        }
        Node::Object(entries) => {
            out.push('{');
            for (index, (key, value)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write_string(out, key);
                out.push_str(": ");
                write_inline(out, value);
            }
            out.push('}');
        }
        scalar => write_scalar(out, scalar),
    }
}

fn write_scalar(out: &mut String, node: &Node) {
    match node {
        Node::Null => out.push_str("null"),
        Node::Bool(true) => out.push_str("true"),
        Node::Bool(false) => out.push_str("false"),
        Node::Number(number) => write_number(out, number),
        Node::String(text) => write_string(out, text),
        Node::Array(_) | Node::Object(_) => unreachable!("containers are not scalars"),
    }
}

fn write_value(out: &mut String, node: &Node, depth: usize, in_array: bool) {
    match node {
        Node::Array(items) if items.is_empty() => out.push_str("[]"),
        Node::Object(entries) if entries.is_empty() => out.push_str("{}"),
        _ if in_array && node.inline_in_array() => write_inline(out, node),
        Node::Array(items) => {
            out.push_str("[\n");
            for (index, item) in items.iter().enumerate() {
                indent(out, depth + 1);
                write_value(out, item, depth + 1, true);
                if index + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            indent(out, depth);
            out.push(']');
        }
        Node::Object(entries) => {
            out.push_str("{\n");
            for (index, (key, value)) in entries.iter().enumerate() {
                indent(out, depth + 1);
                write_string(out, key);
                out.push_str(": ");
                write_value(out, value, depth + 1, false);
                if index + 1 < entries.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            indent(out, depth);
            out.push('}');
        }
        scalar => write_scalar(out, scalar),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_rules() {
        let input = r#"{"b": [["one", "two"], [{"text": "a", "i": true}, {"chord": "D"}]],
            "a": {}, "c": [], "d": [{"name": "x", "role": "words"}], "e": 1.0, "f": 1.5,
            "g": "tab\tquote\" é", "h": [1, {"deep": [1]}], "i": -0.0, "j": 1e300}"#;
        let expected = r#"{
  "b": [
    [
      "one",
      "two"
    ],
    [{"text": "a", "i": true}, {"chord": "D"}]
  ],
  "a": {},
  "c": [],
  "d": [
    {"name": "x", "role": "words"}
  ],
  "e": 1,
  "f": 1.5,
  "g": "tab\tquote\" é",
  "h": [
    1,
    {
      "deep": [
        1
      ]
    }
  ],
  "i": 0,
  "j": 1e+300
}
"#;
        let once = reformat(input).unwrap();
        assert_eq!(once, expected);
        assert_eq!(reformat(&once).unwrap(), once);
    }

    #[test]
    fn large_integers_are_exact() {
        assert_eq!(
            reformat("[18446744073709551615, -9223372036854775808]").unwrap(),
            "[\n  18446744073709551615,\n  -9223372036854775808\n]\n"
        );
    }
}
