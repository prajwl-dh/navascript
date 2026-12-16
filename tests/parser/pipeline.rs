//! Cross-crate integration tests for the parser's public seam.
//!
//! These live outside `navascript-parser` so they exercise only what the driver and
//! later phases can actually call: `navascript_parser::parse`.

use navascript_parser::parse;

const FIBONACCI: &str = include_str!("../../examples/fibonacci.ns");
const BAD_SYNTAX: &str = include_str!("../../examples/bad_syntax.ns");

#[test]
fn parses_the_fibonacci_fixture() {
    let output = parse(FIBONACCI);
    assert!(
        !output.diagnostics.has_errors(),
        "{}",
        output.diagnostics.render(FIBONACCI)
    );
    assert_eq!(output.program.items.len(), 2);
    let debug = format!("{:?}", output.program);
    assert!(debug.contains("Function"));
}

#[test]
fn reports_a_positioned_syntax_error() {
    let output = parse(BAD_SYNTAX);
    assert!(output.diagnostics.has_errors());
    let rendered = output.diagnostics.render(BAD_SYNTAX);
    assert!(rendered.contains("<input>:1:14: error:"), "{rendered}");
    assert!(rendered.contains('^'), "{rendered}");
}

#[test]
fn keeps_later_items_after_a_syntax_error() {
    let output = parse(BAD_SYNTAX);
    assert_eq!(output.program.items.len(), 1);
}

/// The front end is total: for any input text, `parse`, diagnostic rendering
/// and type checking return normally (diagnostics, never panics). This drives
/// thousands of deterministic pseudo-random token soups through all three.
#[test]
fn front_end_never_panics_on_random_token_soup() {
    const FRAGMENTS: &[&str] = &[
        "let ",
        "x",
        "42",
        ";",
        "{",
        "}",
        "(",
        ")",
        "if",
        "else",
        "while",
        "do",
        "for",
        "\"str",
        "'",
        "`",
        "//c\n",
        "/*",
        "*/",
        "=>",
        "?.",
        "?.()",
        "[1, 2]",
        "]",
        "function",
        "return",
        "@",
        "#",
        "\\u{110000}",
        "\\xZZ",
        "99999999999999999999999999",
        "1e999",
        "0x",
        "0b2",
        "1_000n",
        "123nfoo",
        "\u{1F600}",
        "===",
        "!==",
        "**",
        "++",
        "--",
        "+=",
        "class",
        "extends",
        "new",
        "this",
        "super(",
        "async",
        "await",
        "try",
        "catch",
        "throw",
        "const",
        "var",
        ": number",
        "| null",
        "&",
        "<T>",
        "import",
        "from",
        "export",
        "\n",
        " ",
        "\t",
        "\u{85}",
        "\"\\u{D800}\"",
        "é",
        "λ",
        "$_",
    ];
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as usize
    };
    for _ in 0..3000 {
        let fragments = next() % 48;
        let mut source = String::new();
        for _ in 0..fragments {
            source.push_str(FRAGMENTS[next() % FRAGMENTS.len()]);
        }
        let output = parse(&source);
        let _ = output.diagnostics.render(&source);
        let _ = format!("{:?}", output.program);
        let _ = navascript_typechecker::check(&output.program, &source);
    }
}
