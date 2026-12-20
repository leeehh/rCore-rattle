//! The supported extension grammar. Only a parsed node can be erased.
//! AnTT terms are opaque to this pass; Rattle/AnTT must still check them.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Dialect,
    Attribute,
    Clause,
    GhostImport,
    GhostField,
    GhostDeclaration,
    GhostDefinition,
    Proof,
}

pub(crate) struct Annotation {
    pub kind: Kind,
    pub range: Range<usize>,
}

fn name(s: &str) -> bool {
    let mut bytes = s.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z' | b'A'..=b'Z' | b'_'))
        && s != "_"
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn braced_kind(head: &str, body: &str, tail: &str) -> Result<Kind, &'static str> {
    let words: Vec<_> = head.split_ascii_whitespace().collect();
    match (words.as_slice(), tail) {
        (["requires" | "ensures"], "") => Ok(Kind::Clause),
        (["requires" | "ensures", label], "") if name(label) => Ok(Kind::Clause),
        (["ghost", field], suffix) if field.strip_suffix(':').is_some_and(name) => match suffix {
            "" => Ok(Kind::Clause),
            "," => Ok(Kind::GhostField),
            ";" => Ok(Kind::GhostDeclaration),
            _ => Err("unexpected tokens after ghost declaration"),
        },
        (["ghost", member, "="], ";") if name(member) => Ok(Kind::GhostDefinition),
        (["ghost"], ";")
            if matches!(body.split_ascii_whitespace().next(), Some("from" | "use")) =>
        {
            Ok(Kind::GhostImport)
        }
        (["prove!"], ";") => Ok(Kind::Proof),
        _ => Err("unsupported annotation or unexpected tokens after its closing brace"),
    }
}

// Use a common subset of the Rust and AnTT delimiter rules. In particular,
// neither language's comments or quoted text may obscure a closing brace.
fn term_end(text: &str) -> Result<Option<usize>, &'static str> {
    let mut stack = vec!['}'];
    for (i, c) in text.char_indices() {
        if matches!(
            text.as_bytes().get(i..i + 2),
            Some(b"--" | b"{-" | b"-}" | b"//" | b"/*" | b"*/")
        ) {
            return Err("comments inside annotations are unsupported");
        }
        match c {
            '(' => stack.push(')'),
            '[' => stack.push(']'),
            '{' => stack.push('}'),
            ')' | ']' | '}' => {
                if stack.pop() != Some(c) {
                    return Err("unbalanced annotation delimiters");
                }
                if stack.is_empty() {
                    return Ok(Some(i));
                }
            }
            '"' | '\'' | '«' | '»' | '\\' => return Err("quoted terms are unsupported"),
            ';' | '=' | '#' | '!' => return Err("unexpected operator or statement in annotation"),
            _ => {}
        }
    }
    Ok(None)
}

/// Each range is a Rust line-comment token starting with `//@`. Its three
/// marker bytes have already been replaced by spaces in `generated`.
pub(crate) fn parse(generated: &str, marks: &[Range<usize>]) -> Result<Annotation, &'static str> {
    let start = marks[0].start + 3;
    let first = generated[start..marks[0].end].trim_end_matches('\r');
    let kind = match first.trim() {
        "#![dialect(Rust)]" => Some(Kind::Dialect),
        "#[total]" | "#[never_panics]" => Some(Kind::Attribute),
        _ => None,
    };
    if let Some(kind) = kind {
        return Ok(Annotation {
            kind,
            range: start..marks[0].end,
        });
    }
    let (head, rest) = first
        .split_once('{')
        .ok_or("unknown or incomplete //@ annotation")?;
    let body_start = start + head.len() + 1;
    let mut end = marks[0].end;
    if rest.is_empty() {
        // Rattle requires the opening brace of a multiline term to be
        // followed immediately by a line break. Never absorb an unmarked line.
        for m in &marks[1..] {
            let gap = &generated[end..m.start];
            if gap.trim_matches([' ', '\t']) != "\n" && gap.trim_matches([' ', '\t']) != "\r\n" {
                break;
            }
            end = m.end;
        }
    }
    let body = &generated[body_start..end];
    let close = term_end(body)?.ok_or(
        "unclosed annotation: multiline terms need a newline immediately after '{' and //@ on each line"
    )?;
    let term = body[..close].trim();
    if term.is_empty() {
        return Err("empty annotation body");
    }
    let line_end = body[close..]
        .find('\n')
        .map_or(end, |i| body_start + close + i);
    let tail = generated[body_start + close + 1..line_end].trim();
    let kind = braced_kind(head, term, tail)?;
    Ok(Annotation {
        kind,
        range: start..line_end,
    })
}
