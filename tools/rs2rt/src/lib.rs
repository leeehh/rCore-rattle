//! Convert annotated, shared Rust sources into Rattle's Rust dialect.
//! This checks the syntactic projection, not the truth of the contracts.

mod annotation;

use annotation::Kind;
use ra_ap_syntax::{
    AstNode, Direction, Edition, SourceFile, SyntaxKind as K, SyntaxNode, SyntaxToken, WalkEvent,
    algo, ast,
};
use std::ops::Range;

fn diagnostic(src: &str, offset: usize, message: impl std::fmt::Display) -> String {
    let prefix = &src[..offset];
    let line = prefix.bytes().filter(|b| *b == b'\n').count() + 1;
    let column = prefix.rsplit('\n').next().unwrap().chars().count() + 1;
    format!("{line}:{column}: {message}")
}

fn rust(text: &str) -> Result<SyntaxNode, String> {
    let parsed = SourceFile::parse(text, Edition::Edition2021);
    if let Some(err) = parsed.errors().first() {
        return Err(diagnostic(text, err.range().start().into(), err));
    }
    Ok(parsed.syntax_node())
}

fn code(node: &SyntaxNode) -> impl Iterator<Item = SyntaxToken> {
    node.descendants_with_tokens()
        .filter_map(|e| e.into_token())
        .filter(|t| !t.kind().is_trivia())
}

// A macro name supplied by a capture or repetition evades the static name
// check below. Treat a token group such as $(...)* as one possible callee.
fn computed_macro(bang: &SyntaxToken) -> bool {
    let prev = |e| algo::non_trivia_sibling(e, Direction::Prev);
    let Some(before) = prev(bang.clone().into()) else {
        return false;
    };
    let name = match before.kind() {
        K::PLUS | K::STAR | K::QUESTION => prev(before).filter(|e| e.kind() == K::TOKEN_TREE),
        _ => Some(before),
    };
    // Only the right side of a macro_rules! arm substitutes metavariables.
    name.and_then(prev).is_some_and(|e| e.kind() == K::DOLLAR)
        && bang.parent_ancestors().any(|tree| {
            tree.parent()
                .and_then(|p| p.parent())
                .is_some_and(|p| p.kind() == K::MACRO_RULES)
                && prev(tree.into()).is_some_and(|e| e.kind() == K::R_ANGLE)
        })
}

// A cfg hidden in an opaque token tree is still a condition. Recognize the
// one allowed form structurally, never by searching inside comments/strings.
fn check_source(root: &SyntaxNode, src: &str) -> Result<(), String> {
    for node in root.descendants() {
        let error = |msg: &str| diagnostic(src, node.text_range().start().into(), msg);
        match node.kind() {
            K::ATTR => {
                let attr = ast::Attr::cast(node.clone()).unwrap();
                let name = attr
                    .meta()
                    .and_then(|m| m.simple_name())
                    .unwrap_or_default();
                match name.trim_start_matches("r#") {
                    "cfg"
                        if code(&node)
                            .map(|t| t.text().to_owned())
                            .eq(["#", "[", "cfg", "(", "test", ")", "]"]) => {}
                    "cfg" | "cfg_attr" => return Err(error("only #[cfg(test)] is allowed")),
                    "path" => return Err(error("external module paths are unsupported")),
                    "total" | "never_panics" | "dialect" | "unconfined" | "partial"
                    | "confined" => {
                        return Err(error("Rattle attributes must use //@"));
                    }
                    _ => {}
                }
            }
            K::MACRO_DEF => {
                return Err(error("only macro_rules! definitions are supported"));
            }
            _ => {}
        }
    }
    let mut tokens = code(root).peekable();
    while let Some(t) = tokens.next() {
        let error = |msg: &str| diagnostic(src, t.text_range().start().into(), msg);
        if matches!(t.text(), "requires" | "ensures" | "ghost" | "gen") {
            return Err(error("reserved Rattle identifier in Rust source"));
        }
        // Attributes inside token trees are invisible to the AST checks above.
        if t.parent().is_some_and(|p| p.kind() == K::TOKEN_TREE) {
            if t.kind() == K::POUND {
                return Err(error("attributes in macro token trees are unsupported"));
            }
            if t.kind() == K::BANG
                && computed_macro(&t)
                && tokens.peek().is_some_and(|next| next.kind() != K::EQ)
            {
                return Err(error("dynamic macro calls are unsupported"));
            }
        }
        let name = t.text().trim_start_matches("r#");
        // Check imports too: an alias can otherwise hide an include!
        // or a target-dependent expression from the invocation check.
        if matches!(
            name,
            "cfg"
                | "cfg_attr"
                | "cfg_if"
                | "cfg_select"
                | "debug_assert"
                | "debug_assert_eq"
                | "debug_assert_ne"
                | "include"
                | "include_bytes"
                | "include_str"
                | "env"
                | "option_env"
                | "file"
                | "module_path"
                | "prove"
        ) && (tokens.peek().is_some_and(|next| next.text() == "!")
            || t.parent_ancestors()
                .any(|p| matches!(p.kind(), K::USE | K::TOKEN_TREE)))
        {
            return Err(error(&format!("unsupported macro or import: {name}")));
        }
    }
    Ok(())
}

/// A gap is identified by the first non-comment token to its right. Check
/// the surrounding AST, so that a brace in a type or macro is not a body.
fn at_boundary(next: &SyntaxToken, list: K) -> bool {
    if next.text() == "}" && next.parent().is_some_and(|p| p.kind() == list) {
        // There is no statement slot after a block's final expression.
        return !next
            .parent()
            .and_then(ast::StmtList::cast)
            .is_some_and(|block| block.tail_expr().is_some());
    }
    next.parent_ancestors().any(|n| {
        n.parent().is_some_and(|p| p.kind() == list)
            && n.kind() != K::ATTR
            && code(&n).next().as_ref() == Some(next)
    })
}

fn allowed(kind: Kind, before: Option<&SyntaxToken>, after: Option<&SyntaxToken>) -> bool {
    if kind == Kind::Dialect {
        return before.is_none();
    }
    let Some(next) = after else {
        return kind == Kind::GhostImport;
    };
    match kind {
        Kind::Dialect => unreachable!(),
        Kind::Clause => next.parent_ancestors().filter_map(ast::Fn::cast).any(|f| {
            f.body()
                .and_then(|b| b.stmt_list())
                .and_then(|s| s.l_curly_token())
                .as_ref()
                == Some(next)
                || f.semicolon_token().as_ref() == Some(next)
        }),
        Kind::Attribute => next.parent_ancestors().filter_map(ast::Fn::cast).any(|f| {
            // Existing attributes may precede ours, but not visibility,
            // qualifiers, or any part of a parameter or return type.
            let offset = next.text_range().start();
            f.syntax()
                .children_with_tokens()
                .take_while(|child| child.text_range().start() < offset)
                .all(|child| {
                    child.kind().is_trivia()
                        || child.kind() == K::ATTR && child.text_range().end() <= offset
                })
        }),
        Kind::GhostImport => at_boundary(next, K::SOURCE_FILE) || at_boundary(next, K::ITEM_LIST),
        Kind::GhostField => {
            before.is_some_and(|t| matches!(t.text(), "{" | ","))
                && at_boundary(next, K::RECORD_FIELD_LIST)
        }
        Kind::GhostDeclaration | Kind::GhostDefinition => {
            // Only the innermost associated-item list owns this gap. In particular,
            // an inherent impl nested in a trait method cannot define a ghost.
            if !at_boundary(next, K::ASSOC_ITEM_LIST) {
                return false;
            }
            let Some(owner) = next
                .parent_ancestors()
                .find(|n| n.kind() == K::ASSOC_ITEM_LIST)
                .and_then(|list| list.parent())
            else {
                return false;
            };
            if kind == Kind::GhostDeclaration {
                owner.kind() == K::TRAIT
            } else {
                ast::Impl::cast(owner)
                    .is_some_and(|i| i.trait_().is_some() && i.excl_token().is_none())
            }
        }
        Kind::Proof => {
            at_boundary(next, K::STMT_LIST) && next.parent_ancestors().any(|n| n.kind() == K::FN)
        }
    }
}

// Compare the parsed tree, including all node boundaries (modules, signatures,
// expressions), token kinds, source positions and exact executable spelling.
fn same_rust(left: &SyntaxNode, right: &SyntaxNode) -> bool {
    fn events(node: &SyntaxNode) -> impl Iterator<Item = (bool, K, Option<SyntaxToken>)> {
        node.preorder_with_tokens().filter_map(|e| {
            let (enter, element) = match e {
                WalkEvent::Enter(el) => (true, el),
                WalkEvent::Leave(el) => (false, el),
            };
            let k = element.kind();
            (!k.is_trivia()).then(|| (enter, k, element.into_token()))
        })
    }
    let mut projected = events(right);
    for (enter, kind, token) in events(left) {
        let Some((other_enter, other_kind, other_token)) = projected.next() else {
            return false;
        };
        if (enter, kind) != (other_enter, other_kind) {
            return false;
        }
        if let (Some(a), Some(b)) = (token, other_token)
            && (a.text_range() != b.text_range() || a.text() != b.text())
        {
            return false;
        }
    }
    projected.next().is_none()
}

/// Generate a UTF-8 source file with an identity byte/line map. Errors use
/// one-based source line and character column numbers.
pub fn convert(src: &str) -> Result<String, String> {
    let root = rust(src)?;
    check_source(&root, src)?;
    let mut marks = Vec::<Range<usize>>::new();
    let mut tokens = Vec::new();
    let mut output = src.as_bytes().to_vec();
    for t in root
        .descendants_with_tokens()
        .filter_map(|e| e.into_token())
    {
        if !t.kind().is_trivia() {
            tokens.push(t);
        } else if t.kind() == K::COMMENT && t.text().starts_with("//@") {
            let r: Range<usize> = t.text_range().into();
            if t.parent().is_some_and(|p| p.kind() == K::TOKEN_TREE) {
                return Err(diagnostic(
                    src,
                    r.start,
                    "annotations in macro token trees are unsupported",
                ));
            }
            let prefix = src[..r.start].rsplit('\n').next().unwrap();
            if !prefix.bytes().all(|b| matches!(b, b' ' | b'\t')) {
                return Err(diagnostic(src, r.start, "//@ must start a standalone line"));
            }
            output[r.start..r.start + 3].fill(b' ');
            marks.push(r);
        }
    }
    let generated = String::from_utf8(output).unwrap();
    let mut projected = generated.as_bytes().to_vec();
    let mut rest = marks.as_slice();
    let mut dialect = false;
    while let Some(first) = rest.first() {
        let error = |msg: &str| diagnostic(src, first.start, msg);
        let node = annotation::parse(&generated, rest).map_err(error)?;
        let i = tokens.partition_point(|t| usize::from(t.text_range().end()) <= first.start);
        if !allowed(node.kind, tokens[..i].last(), tokens.get(i)) {
            return Err(error(&format!("misplaced {:?} annotation", node.kind)));
        }
        if node.kind == Kind::Dialect {
            if dialect {
                return Err(error("duplicate dialect declaration"));
            }
            dialect = true;
        } else if !dialect {
            return Err(error("start the module with //@ #![dialect(Rust)]"));
        }
        // Erase only the parsed node, not a list of marked lines.
        for b in &mut projected[node.range.clone()] {
            if !matches!(*b, b'\n' | b'\r') {
                *b = b' '
            }
        }
        rest = &rest[rest.partition_point(|m| m.start < node.range.end)..];
    }
    if !dialect {
        return Err(diagnostic(src, 0, "missing //@ #![dialect(Rust)]"));
    }
    let erased = String::from_utf8(projected).unwrap();
    if !same_rust(&root, &rust(&erased)?) {
        return Err(diagnostic(
            src,
            0,
            "executable Rust changed after erasing annotations",
        ));
    }
    Ok(generated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_rejects_module_signature_and_body_drift() {
        let src = "mod a { fn id(x: u32) -> u32 { x } }";
        let original = rust(src).unwrap();
        for changed in [
            src.replace("mod a", "mod b"),
            src.replace("id(", "no("),
            src.replace("u32", "i32"),
            src.replace("{ x }", "{ 0 }"),
        ] {
            assert!(!same_rust(&original, &rust(&changed).unwrap()));
        }
    }
}
