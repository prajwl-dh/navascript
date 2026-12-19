//! Differential tests: the self-hosted lexer must produce the same tokens and
//! errors as the other implementation on the same source text.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn hex_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn rust_dump(source: &str) -> String {
    let lexed = navascript_lexer::tokenize(source);
    let mut out = String::new();
    for token in &lexed.tokens {
        out.push_str(&format!(
            "T {} {} {} {}\n",
            token.kind as u32,
            token.start,
            token.end,
            hex_encode(&token.lexeme)
        ));
    }
    for error in &lexed.errors {
        out.push_str(&format!(
            "E {} {} {}\n",
            error.start,
            error.end,
            hex_encode(&error.message)
        ));
    }
    out
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn collect_ns_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(directory)
        .expect("read directory")
        .map(|entry| entry.expect("directory entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_ns_files(&path, files);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("ns") {
            files.push(path);
        }
    }
}

const INLINE_CASES: &[(&str, &str)] = &[
    ("empty", ""),
    ("variable declaration", "let x = 42;"),
    ("longest operators", "a===b !== c <= d => e"),
    ("comments", "// line\nlet /* block */ x = 1;"),
    ("unterminated string", "\"oops"),
    ("escapes", "\"a\\nb\""),
    ("loop keywords", "while do for break continue"),
    ("new operators", "** ++ -- += -= *= /= %= ?"),
    (
        "based literals and unicode identifier",
        "let café = 0xFF + 0b1010 + 0o17 + 1_000;",
    ),
    ("unicode and hex escapes", "\"\\x41\\u{42}\\u0043\""),
    ("optional chaining", "a?.b?.[0]"),
    ("invalid escapes", "\"\\xGG\\uZZZZ\""),
    ("unknown character", "let x = @;"),
    ("bigint literals", "123n 0xffn 1_000n 0b10n 0o17n 42"),
    ("fractional bigint", "1.5n"),
    ("bigint suffix longer word", "123nfoo"),
    (
        "module keywords",
        "import { a } from \"./m.ns\"; export function f() {}",
    ),
    ("union and intersection", "string | null & X"),
    ("class keywords", "class A extends B { new this super }"),
    ("exception keywords", "throw try catch finally"),
    ("async keywords", "async await"),
    ("optional call", "f?.()"),
    ("radix without digits", "let x = 0x;"),
    ("radix bigint without digits", "0xn"),
    ("unterminated block comment", "let x = 1; /* never closed"),
    ("unterminated escape at eof", "\"abc\\"),
    ("empty unicode escape", "\"\\u{}\""),
    ("truncated unicode escape", "\"\\u12\""),
    ("truncated hex escape", "\"\\x4\""),
    ("string with raw newline", "\"line one\nline two\""),
    (
        "unicode whitespace",
        "\u{00A0}let\u{3000}x\u{2028}=\u{2029}1;",
    ),
    (
        "unicode identifiers",
        "let αβ = 1; let x١ = 2; let $_y = 3;",
    ),
    ("emoji unknown", "let x = 😀;"),
    ("number forms", "1.5e+3 1e 1e+ 1. 0x1_0 0x_1 1__2"),
    ("crlf comments", "// a\r\nlet x = 1;\r\n/* b\r\n */"),
    ("comment delimiters", "/ /* */ // no newline"),
    ("single quoted string", "'it\\'s'"),
    (
        "all punctuation",
        "( ) { } [ ] , ; : . + - * / % = ! ? & | < >",
    ),
    ("dot forms", "a.b ... a?.b ? . ?."),
];

#[test]
fn self_hosted_lexer_matches_rust_on_cases_and_repository_sources() {
    if !navascript_driver::build::native_tools_available() {
        eprintln!("skipping self-hosted lexer test: native toolchain not available");
        return;
    }
    let root = repo_root();
    let workdir =
        std::env::temp_dir().join(format!("navascript-selfhost-lexer-{}", std::process::id()));
    let _ = fs::remove_dir_all(&workdir);
    fs::create_dir_all(&workdir).expect("create work dir");
    let binary = workdir.join("lexer-dump");

    let build = Command::new(env!("CARGO_BIN_EXE_navascript"))
        .arg("build")
        .arg(root.join("selfhost/lexer_main.ns"))
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run navascript build for self-hosted lexer");
    assert!(
        build.status.success(),
        "self-hosted lexer failed to build:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build.stdout),
        String::from_utf8_lossy(&build.stderr)
    );

    let mut cases: Vec<(String, String)> = INLINE_CASES
        .iter()
        .map(|(name, source)| (name.to_string(), source.to_string()))
        .collect();

    let mut files = Vec::new();
    for directory in [
        "examples",
        "benchmarks",
        "selfhost",
        "tests/compatibility/corpus",
    ] {
        collect_ns_files(&root.join(directory), &mut files);
    }
    for path in files {
        let source = fs::read_to_string(&path).expect("read NavaScript source");
        cases.push((
            path.strip_prefix(&root).unwrap().display().to_string(),
            source,
        ));
    }

    let case_path = workdir.join("case.ns");
    for (name, source) in cases {
        fs::write(&case_path, &source).expect("write case");
        let expected = rust_dump(&source);
        let output = Command::new(&binary)
            .arg(&case_path)
            .output()
            .expect("run self-hosted lexer");
        assert!(
            output.status.success(),
            "self-hosted lexer failed on {name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let actual = String::from_utf8(output.stdout).expect("lexer output is valid text");
        if actual != expected {
            let mut detail = String::new();
            let expected_lines: Vec<&str> = expected.lines().collect();
            let actual_lines: Vec<&str> = actual.lines().collect();
            let limit = expected_lines.len().max(actual_lines.len());
            for index in 0..limit {
                let want = expected_lines.get(index).copied().unwrap_or("<missing>");
                let got = actual_lines.get(index).copied().unwrap_or("<missing>");
                if want != got {
                    detail.push_str(&format!(
                        "first difference at line {}:\n  rust:      {}\n  navascript: {}\n",
                        index + 1,
                        want,
                        got
                    ));
                    break;
                }
            }
            panic!("self-hosted lexer differs between implementations on {name}:\n{detail}");
        }
    }

    let _ = fs::remove_dir_all(&workdir);
}
