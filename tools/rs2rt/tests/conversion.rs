use rs2rt::convert;

const HEADER: &str = "//@ #![dialect(Rust)]\n";

fn checked(body: &str) -> String {
    convert(&format!("{HEADER}{body}")).unwrap()
}

fn rejects(body: &str) {
    let result = convert(&format!("{HEADER}{body}"));
    assert!(result.is_err(), "accepted {body:?}");
}

#[test]
fn preserves_layout_and_ignores_markers_in_rust_tokens() {
    let body = r####"//! //@ #![dialect(Rattle)]
/// //@ #[cfg(unix)]
// ordinary //@ remove_me
/* outer
   /* inner */
   //@ unsafe { write() }
*/
const S: &str = "hello
//@ this isn't a contract";
const B: &[u8] = br###"some
//@ ensures { no }
"###;
const R: &str = r#"quote "
//@ not a contract
"#;
const C: char = '/';
fn borrow<'a>(x: &'a u32) -> &'a u32 { x }
"####;
    assert_eq!(checked(body), format!("    #![dialect(Rust)]\n{body}"));
}

#[test]
fn multiline_where_clause_named_contract_and_statement() {
    let body = r#"    //@ #[total]
pub fn choose<T>(x: T) -> T
where
    T: Copy,
    //@ requires good { ⊤ }
    //@ ensures {
    //@     result ≡ x
    //@ }
{
    //@ prove! { (x ≡ x) };
    x
}"#;
    for source in [body.to_owned(), body.replace('\n', "\r\n")] {
        let input = format!("{HEADER}{source}");
        let output = convert(&input).unwrap();
        assert_eq!(output.len(), input.len());
        assert_eq!(output, input.replace("//@", "   "));
    }
}

#[test]
fn ghost_imports_fields_and_parameters() {
    let body = r#"//@ ghost { from std.List use map };
struct Pair {
    left: u32,
    right: u32,
    //@ ghost sorted: { left ≤ right },
}
impl Pair {
    //@ #[never_panics]
    fn first(&self) -> u32
        //@ ghost limit: { ℕ }
        //@ requires { self.now.left ≤ limit }
        //@ ensures { result ≡ self.now.left }
    {
        self.left
    }
}"#;
    assert_eq!(
        checked(body),
        format!("{HEADER}{body}").replace("//@", "   ")
    );
}

#[test]
fn trait_contracts_keep_the_rust_semicolon_and_offsets() {
    let port = include_str!("../fixtures/shared/port.rs");
    for source in [port.to_owned(), port.replace('\n', "\r\n")] {
        assert_eq!(convert(&source).unwrap(), source.replace("//@", "   "));
    }
    checked(
        r#"trait TPort {
    fn f(&self);
    //@ ghost first: { Self → ℕ };
    //@ ghost second: { Self → ℕ };
}
impl<T> TPort for S<T> {
    //@ ghost first = {
    //@     λ it. it.x
    //@ };
    fn f(&self) {}
    //@ ghost second = { λ it. it.y };
}"#,
    );
}

#[test]
fn ghost_members_must_belong_to_the_right_associated_item_list() {
    let decl = "//@ ghost next: { Self → ℕ };";
    let def = "//@ ghost next = { λ it. it.x };";
    for body in [
        format!("{decl}\ntrait P {{}}"),
        format!("trait P {{\n{def}\n}}"),
        format!("impl P for S {{\n{decl}\n}}"),
        format!("impl S {{\n{def}\n}}"),
        format!("impl !P for S {{\n{def}\n}}"),
        format!("trait P {{ fn f()\n{decl}\n; }}"),
        format!("trait P {{ #[cfg(test)]\n{decl}\nfn f(); }}"),
        format!("trait P {{ fn f() {{\n{decl}\n}} }}"),
        format!("impl P for S {{ fn f() {{ impl S {{\n{def}\n}} }} }}"),
        format!("impl P for S {{ fn f(\n{def}\n) {{}} }}"),
        format!("struct S {{\n{decl}\nx: u64 }}"),
    ] {
        rejects(&body);
    }
}

#[test]
fn reject_bad_member_names_and_injected_code() {
    for decl in [
        "ghost _: { ℕ };",
        "ghost 2x: { ℕ };",
        "ghost x: { ℕ }",
        "ghost x: { ℕ }; fn extra();",
        "ghost x: { ℕ } = { 0 };",
    ] {
        rejects(&format!("trait P {{\n//@ {decl}\n}}"));
    }
    for def in [
        "ghost x.y = { λ it. it.x };",
        "ghost x = { };",
        "ghost x = { λ it. it.x }",
        "ghost x = { λ it. it.x }; fn extra() {}",
        "ghost x = { λ it. it.x = 0 };",
        "ghost x = { λ it. {{ it.x; 1 }} };",
    ] {
        rejects(&format!("impl P for S {{\n//@ {def}\n}}"));
    }
}

#[test]
fn preserves_declarative_macros_including_nested_rules() {
    let body = r#"macro_rules! flag { () => { true } }

#[macro_export]
macro_rules! forward {
    ($body:block) => {{
        macro_rules! route { ($value:expr) => { $crate::send($value) }; }
        $body
    }};
    ($($args:tt)+) => { $crate::send_all!($($args)+) };
}
fn f() { forward!({ route!("//@ cfg!(test)"); }); }
fn keep_operators() { m!(x + !flag, (y) * !z, $name!()); }
macro_rules! sum { ($x:expr, $y:expr) => { ($x) + !$y }; }
macro_rules! different { ($a:expr, $b:expr) => { $a != $b }; }
macro_rules! invert_all { ($($x:expr),*) => { [$( !$x ),*] }; }
"#;
    assert_eq!(checked(body), format!("    #![dialect(Rust)]\n{body}"));
}

#[test]
fn reject_hidden_attributes_annotations_and_macros() {
    for template in [
        "#[cfg(test)] fn f() {}",
        r#"#[path = "file.rs"] mod hidden;"#,
        "#[$name] fn f() {}",
        "cfg!(test)",
        r#"outer!(r#env!("APP"))"#,
        "use core::include as load;",
        r#"macro_rules! nested { () => { include_str!("input") } }"#,
        "$name!()",
        "$crate::$name /* comment */ !()",
        "\n//@ prove! { 1 ≡ 1 };\n",
    ] {
        rejects(&format!(
            "macro_rules! m {{ ($name:ident) => {{ {template} }} }}"
        ));
    }
    rejects("macro_rules! m { ($($name:tt)+) => { $($name)+!() } }");
    rejects("macro m() { true }");
}

#[test]
fn allow_only_test_configuration() {
    checked("#[cfg ( test )]\nmod tests { #[test] fn run() {} }");
    checked("const TEXT: &str = \"cfg!(unix) #[cfg_attr(test, inline)]\";");
    for body in [
        "#[cfg(unix)] fn f() {}",
        "#![cfg(test)]",
        "#[cfg(not(test))] fn f() {}",
        "#[cfg(any(test))] fn f() {}",
        "#[cfg_attr(test, inline)] fn f() {}",
        "fn f() { if cfg!(test) {} }",
        "fn f() { println!(\"{}\", cfg!(feature = \"alt\")); }",
        r#"fn f() -> u32 { core::cfg_select! { target_arch = "riscv64" => 1, _ => 2 } }"#,
        "use core::cfg_select as choose;",
        "use core::{r#cfg_select as choose};",
        r#"use core::include as load; load!("other.rs");"#,
        "fn f() { debug_assert!({ side_effect(); true }); }",
        r#"const E: &str = env!("APP");"#,
        r#"fn f() -> bool { file!().ends_with(".rs") }"#,
        "use core::module_path as caller;",
        "include!(\"other.rs\");",
        "#[path = \"other.rs\"] mod hidden;",
        "#[total] fn f() {}",
        "fn f() { prove! { 1 }; }",
        "fn ghost() {}",
    ] {
        rejects(body);
    }
}

#[test]
fn errors_refer_to_original_file_positions() {
    let msg = convert(&format!("{HEADER}fn f() {{}} //@ #[total]")).unwrap_err();
    assert!(msg.starts_with("2:11:"), "{msg}");
    let msg = convert(&format!("{HEADER}\n  //@ let x = 3;\n")).unwrap_err();
    assert!(msg.starts_with("3:3:"), "{msg}");
    assert!(convert("fn unmarked() {}").is_err());
    rejects("fn broken( {}");
    rejects("//@ #![dialect(Rust)]");
    rejects("//@ #![dialect(Rattle)]");
    rejects("//@ #[cfg(test)]\nfn f() {}");
}

#[test]
fn reject_annotations_outside_their_grammar_positions() {
    for body in [
        "//@ requires { ⊤ }\nfn f() {}",
        "fn f(\n//@ requires { ⊤ }\nx: u32) {}",
        "fn f()\n//@ ensures { ⊤ }\n-> u32 { 0 }",
        "fn f<T>()\n//@ ensures { ⊤ }\nwhere T: Copy {}",
        "fn f() {\n//@ ensures { ⊤ }\n}",
        "fn f() {\n//@ #[total]\nlet _ = 5;\n}",
        "pub\n//@ #[total]\nfn f() {}",
        "//@ #[total]\nstruct S;",
        "fn f() { call!(\n//@ prove! { ⊤ };\n); }",
        "fn f() { let a =\n//@ prove! { ⊤ };\n1; }",
        "fn f() -> u32 { 3\n//@ prove! { ⊤ };\n}",
        "fn f() {\n//@ ghost { use std.Nat };\n}",
        "struct S { a: u32\n//@ ghost ok: { ⊤ },\n}",
        "fn f() {\n//@ ghost a: { ℕ }\n}",
        "//@ prove! { ⊤ };",
    ] {
        rejects(body);
    }
}

#[test]
fn no_executable_tokens_or_hidden_delimiters() {
    for ann in [
        "if false { return 10; }",
        "let injected = 1;",
        "#[total] fn injected() {}",
        "ensures { ⊤ } { 0 } fn extra()",
        "ensures { ok } // {",
        "ensures { ⊤ /* } */ }",
        "ensures { ⊤ -- }",
        "ensures { \"}\" }",
        "ensures { «}» }",
        "ensures { let x = 3; }",
        "ensures { unsafe { *ptr = 1; } }",
        "ensures { ⊤ } ensures { ⊤ }",
        "ensures { ⊤ };",
        "ensures { ⊤ }\n//@ { return 3; }",
        "ensures { [x) }",
        "ensures {}",
        "ensures {\n// not marked\n//@ }",
        "ensures { a\n//@ }",
        "ensures { \n//@ ⊤\n//@ }",
    ] {
        rejects(&format!("fn f() -> u32\n//@ {ann}\n{{ 1 }}"));
    }
    rejects("fn f() {\n//@ prove! { ⊤ }; write();\n}");
    rejects("fn f() {\n//@ prove! { ⊤ }\n}");
}
