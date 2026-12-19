//! End-to-end tests: compile a `.ns` file to a native executable and run it.

use std::path::{Path, PathBuf};
use std::process::Command;

fn output_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("navascript-native-{}-{name}", std::process::id()))
}

fn compile(source: &str, name: &str, extra: &[&str]) -> Option<PathBuf> {
    if !navascript_driver::build::native_tools_available() {
        eprintln!("skipping native test: native toolchain not available");
        return None;
    }
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(source);
    let output = output_path(name);
    let status = Command::new(env!("CARGO_BIN_EXE_navascript"))
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&output)
        .args(extra)
        .status()
        .expect("run navascript build");
    assert!(status.success(), "navascript build failed for {name}");
    Some(output)
}

#[test]
fn fibonacci_prints_55_natively() {
    let Some(binary) = compile("fibonacci.ns", "fib", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run fibonacci");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "55",
        "native fibonacci output"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn multiple_functions_with_distinct_value_id_ranges_compile() {
    let Some(binary) = compile("multifunction.ns", "multi", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run multifunction program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "5");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn booleans_print_as_true_or_false() {
    let Some(binary) = compile("booleans.ns", "booleans", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run booleans program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "false\ntrue\nfalse\ntrue\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn numbers_print_without_precision_loss() {
    let Some(binary) = compile("numbers.ns", "numbers", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run numbers program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "1234567.89\n0.00001234\n1.5\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn strings_run_natively() {
    let Some(binary) = compile("strings.ns", "strings", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run strings program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "hello world\n11\nh\ntrue\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn arrays_run_natively() {
    let Some(binary) = compile("arrays.ns", "arrays", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run arrays program");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n42\n3\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn objects_run_natively() {
    let Some(binary) = compile("objects.ns", "objects", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run objects program");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "3\n9\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn dynamic_indices_and_string_coercion_run_natively() {
    let Some(binary) = compile("dynamic_access.ns", "dynamic", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run dynamic_access program");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "20\nb\na1\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn object_fields_keep_their_declared_order() {
    let Some(binary) = compile("object_fields.ns", "object-fields", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run object_fields program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "navascript\n2\ntrue\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn out_of_bounds_index_is_a_runtime_error() {
    let Some(binary) = compile("runtime_error.ns", "runtime-error", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run runtime_error program");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("array index out of bounds"), "{stderr}");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn negative_dynamic_string_index_is_a_runtime_error() {
    let Some(binary) = compile("string_index_error.ns", "string-index-error", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run string index error program");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("string index out of bounds"), "{stderr}");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn fractional_dynamic_index_is_a_runtime_error() {
    let Some(binary) = compile("index_conversion_error.ns", "index-conversion-error", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run index conversion error program");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("index must be a finite integer"),
        "{stderr}"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn loops_run_natively() {
    let Some(binary) = compile("loops.ns", "loops", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run loops program");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "15\n24\n3\n7\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn for_of_runs_natively() {
    let Some(binary) = compile("for_of.ns", "for-of", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run for_of program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "60\nabc\n10\n20\n30\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn break_and_continue_run_natively() {
    let Some(binary) = compile("break_continue.ns", "break-continue", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run break/continue program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "4\n9\n3\n2\n4\n2\n3\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn optional_chaining_runs_natively() {
    let Some(binary) = compile("optional.ns", "optional", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run optional chaining program");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "navascript\nb\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn arrows_run_natively() {
    let Some(binary) = compile("arrows.ns", "arrows", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run arrows program");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "5\n25\npositive\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn new_operators_run_natively() {
    let Some(binary) = compile("operators.ns", "operators", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run operators program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "255\n10\n15\n1000\n15\n12\n24\n6\n0\n8\n3\n3\n4\n3\n3\n2\nhi!\nABC\n3\nyes\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn bigints_run_natively() {
    let Some(binary) = compile("bigint.ns", "bigint", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run bigint program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "123\n255\n1000\n133\n113\n246\n12\n3\n256\ntrue\ntrue\n-123\n2\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn transitive_extensionless_imports_resolve() {
    if !navascript_driver::build::native_tools_available() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("navascript-modules-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(
        dir.join("a.ns"),
        "export function offset(): number { return 5; }",
    )
    .expect("write a.ns");
    std::fs::write(
        dir.join("b.ns"),
        "import { offset } from \"./a\";\nexport function addOffset(x: number): number { return x + offset(); }",
    )
    .expect("write b.ns");
    let main = dir.join("main.ns");
    std::fs::write(
        &main,
        "import { offset } from \"./a\";\nimport { addOffset } from \"./b\";\nconsole.log(offset());\nconsole.log(addOffset(10));",
    )
    .expect("write main.ns");
    let output = dir.join("main-bin");
    let status = Command::new(env!("CARGO_BIN_EXE_navascript"))
        .arg("build")
        .arg(&main)
        .arg("-o")
        .arg(&output)
        .status()
        .expect("run navascript build");
    assert!(
        status.success(),
        "navascript build failed for transitive imports"
    );
    let run = Command::new(&output).output().expect("run module program");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "5\n15\n");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn modules_resolve_and_link_natively() {
    let Some(binary) = compile("modules.ns", "modules", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run modules program");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "42\n3\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn unions_and_intersections_run_natively() {
    let Some(binary) = compile("unions.ns", "unions", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run unions program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "10\nnull\nx\n2\ntrue\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn classes_and_inheritance_run_natively() {
    let Some(binary) = compile("classes.ns", "classes", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run classes program");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "5\n9\nq\n3\n30\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn generics_run_natively() {
    let Some(binary) = compile("generics.ns", "generics", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run generics program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "42\nnavascript\ntrue\n1\na\n7\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn optional_calls_run_natively() {
    let Some(binary) = compile("optional_call.ns", "optional-call", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run optional call program");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "hi navascript\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn closures_and_higher_order_functions_run_natively() {
    let Some(binary) = compile("closures.ns", "closures", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run closures program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "15\n42\n8\n7\n13\n1\n2\n2\n2\n6\n7\n10\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn async_await_runs_natively() {
    let Some(binary) = compile("async_await.ns", "async-await", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run async program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "10\n6\nhello\n2\n4\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn exceptions_run_natively() {
    let Some(binary) = compile("exceptions.ns", "exceptions", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run exceptions program");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "bad value\ncleanup\nafter\ninner\nouter continues\nnormal\nnormal cleanup\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn release_mode_prints_the_same_result() {
    if !navascript_driver::build::optimized_native_tools_available() {
        return;
    }
    let Some(binary) = compile("fibonacci.ns", "fib-release", &["--release"]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run fibonacci");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "55");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn emit_ir_prints_backend_ir_without_linking() {
    if !navascript_driver::build::native_tools_available() {
        return;
    }
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/fibonacci.ns");
    let output = Command::new(env!("CARGO_BIN_EXE_navascript"))
        .args(["build", "--emit-ir"])
        .arg(source)
        .output()
        .expect("run navascript build --emit-ir");
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("define double @navascript_fibonacci"),
        "{text}"
    );
    assert!(text.contains("target triple"), "{text}");
}

#[test]
fn self_hosting_stdlib_builtins_run_natively() {
    let Some(binary) = compile("self_host_stdlib.ns", "stdlib", &[]) else {
        return;
    };
    let directory = std::env::temp_dir().join(format!("nava-stdlib-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&directory);
    let input = directory.join("input.txt");
    let output = directory.join("output.txt");
    std::fs::write(&input, "abcdef").expect("write input");
    let run = Command::new(&binary)
        .arg(&input)
        .arg(&output)
        .output()
        .expect("run stdlib program");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "2\n6\nabc\n1\n97\ndef\n\n-1\n-1\n98\n2\n9\ntrue\ntrue\n-1\n0\n"
    );
    assert_eq!(std::fs::read_to_string(&output).expect("read output"), "ab");
    let _ = std::fs::remove_dir_all(&directory);
    let _ = std::fs::remove_file(binary);
}

#[test]
fn tagged_values_run_natively() {
    let Some(binary) = compile("tagged_values.ns", "tagged", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run tagged values");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "0\n42\n3\ntagged\n1\n7\n2\ntrue\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn console_values_print_natively() {
    let expected = "[1, 2]\n{x: 1, y: two}\n[alpha, beta]\n[[1, 2], [3]]\n\
                    [true, false]\n[1, 2]\n[hi, null, 3]\n42\n[Function]\n\
                    falsy\ntruthy\nfalsy\ntruthy\n";
    for (name, extra) in [
        ("console-values", &[][..]),
        ("console-values-rel", &["--release"][..]),
    ] {
        let Some(binary) = compile("console_values.ns", name, extra) else {
            return;
        };
        let output = Command::new(&binary).output().expect("run console values");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            expected,
            "console value output ({name})"
        );
        let _ = std::fs::remove_file(binary);
    }
}

#[test]
fn top_level_statements_run_natively() {
    let Some(binary) = compile("top_level_statements.ns", "top-level", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run top-level statements");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "yes\nblock\n3\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn deep_recursion_is_diagnosed_not_a_crash() {
    for (name, extra) in [
        ("deep-recursion", &[][..]),
        ("deep-recursion-rel", &["--release"][..]),
    ] {
        let Some(binary) = compile("deep_recursion.ns", name, extra) else {
            return;
        };
        let output = Command::new(&binary).output().expect("run deep recursion");
        assert!(
            !output.status.success(),
            "deep recursion must fail ({name})"
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "1000\n",
            "bounded recursion result ({name})"
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("stack overflow"),
            "stack overflow diagnostic ({name}): {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let _ = std::fs::remove_file(binary);
    }
}

#[test]
fn null_and_undefined_run_natively() {
    let Some(binary) = compile("null_undefined.ns", "null-undefined", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run null/undefined");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "null\nundefined\nundefined\ntrue\ntrue\n6\nundefined\n\
         undefined\n5\nundefined\nundefined\nundefined\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn untyped_catch_bindings_run_natively() {
    let Some(binary) = compile("catch_bindings.ns", "catch-bindings", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run catch bindings");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "bad\n7\ncaught\npositive\n42\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn async_arrows_run_natively() {
    let Some(binary) = compile("async_arrows.ns", "async-arrows", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run async arrows");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "1\n42\n42\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn field_initializers_run_natively() {
    let Some(binary) = compile("field_initializers.ns", "field-inits", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run field initializers");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "7\n10\n2\n6\n10\nhi\n3\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn promise_methods_run_natively() {
    let Some(binary) = compile("promise_methods.ns", "promise-methods", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run promise methods");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "1\n42\n3\n20\nundefined\n6\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn switch_statements_run_natively() {
    let Some(binary) = compile("switch.ns", "switch", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run switch");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "one\nthree\nother\nB\nC\n0\n2\nboxed two\nsame object\nnull\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn template_literals_run_natively() {
    let Some(binary) = compile("template_literals.ns", "templates", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run template literals");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "hello world\nplain\na3bxc\nn=42, again=42\nnested inner 42 done\n1\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn array_typed_method_params_run_natively() {
    let Some(binary) = compile("method_array_params.ns", "method-array-params", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run method array params");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "6\n5\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn math_object_runs_natively() {
    let Some(binary) = compile("math_object.ns", "math-object", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run Math object");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "2\n9\n2\n-Infinity\nInfinity\n3.5\n2\n-3\n3\n3\n-2\n2\n4\n1024\nNaN\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn overloads_run_natively() {
    let Some(binary) = compile("overloads.ns", "overloads", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run overloads");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "text:hi\nnumber\n");
    let _ = std::fs::remove_file(binary);
}

#[test]
fn string_methods_run_natively() {
    let Some(binary) = compile("string_methods.ns", "string-methods", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run string methods");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "Hello, World\n14\nABC\nabc\ntrue\nfalse\ntrue\ntrue\n7\nel\nlo\nel\n\
         ababab\n005\n5xy\n3\nb\nheLlo\nheLLo\ne\ntrue\nab3c\n42\n31\nNaN\n2.5\ntrue\nfalse\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn array_methods_run_natively() {
    let Some(binary) = compile("array_methods.ns", "array-methods", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run array methods");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "true\n2\n3-1-2\n2\n4\n3,1,2,9\n3\n2,1,3\n2\nundefined\n6,2,4\n3,2\n6\n\
         true\ntrue\n1\nundefined\n3\n1\n2\ntrue\n0\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn json_runs_natively() {
    let Some(binary) = compile("json.ns", "json", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run json");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"a\":1,\"b\":2}\n[1,2,3]\n[\"two\",\"three\"]\n\"a\\\"b\\nc\"\n\
         a,b\n2\n8\n{\"x\":[1,2.5,\"three\",true,null]}\n{\"a\":1,\"b\":2}\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn typeof_and_conversions_run_natively() {
    let Some(binary) = compile("typeof_conversions.ns", "typeof-conversions", &[]) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run typeof/conversions");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "number\nstring\nboolean\nbigint\nobject\nundefined\nobject\nobject\n\
         function\nstring\nobject\nstring\nobject\n42\n0\nNaN\n1\n0\nNaN\n42\n\
         true\nnull\nundefined\n7\nfalse\ntrue\nfalse\n3\n3\ntrue\ntrue\nfalse\nHi\n\u{1F600}\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn utility_globals_run_natively() {
    let Some(binary) = compile("utils.ns", "utils", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run utils");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stderr), "to stderr\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "1\n9\n2\na,b\ntrue\ntrue\n0,1,2,3\ntrue\nassert ok\nto stdout\n"
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn exit_global_terminates_with_code() {
    let Some(binary) = compile("exit_demo.ns", "exit-demo", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run exit demo");
    assert_eq!(output.status.code(), Some(3));
    assert_eq!(String::from_utf8_lossy(&output.stdout), "before exit\n");
    let _ = std::fs::remove_file(binary);
}

fn gc_expected_output() -> &'static str {
    "alive\nkept\nbeta\nalpha\nhello pre-world\nalpha|beta\nparam:beta\nitem-2-tail\nababab\ntrue\nalive\n"
}

#[test]
fn precise_collection_preserves_live_values() {
    let Some(binary) = compile("gc.ns", "gc", &[]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run gc program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        gc_expected_output()
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn optimized_precise_collection_preserves_live_values() {
    if !navascript_driver::build::optimized_native_tools_available() {
        return;
    }
    let Some(binary) = compile("gc.ns", "gc-release", &["--release"]) else {
        return;
    };
    let output = Command::new(&binary).output().expect("run gc release");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        gc_expected_output()
    );
    let _ = std::fs::remove_file(binary);
}

fn run_gc_stress_test(name: &str, extra: &[&str]) {
    let Some(binary) = compile("gc_stress.ns", name, extra) else {
        return;
    };
    let directory =
        std::env::temp_dir().join(format!("nava-gc-stress-{}-{name}", std::process::id()));
    let _ = std::fs::create_dir_all(&directory);
    let input = directory.join("large.txt");
    std::fs::write(&input, "a".repeat(70_000)).expect("write large input");
    let output = Command::new(&binary)
        .arg(&input)
        .output()
        .expect("run gc stress program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "70000\n13200000\n1\naaaaa\n"
    );
    let _ = std::fs::remove_dir_all(&directory);
    let _ = std::fs::remove_file(binary);
}

#[test]
fn automatic_collection_preserves_live_roots() {
    run_gc_stress_test("gc-stress-debug", &[]);
}

#[test]
fn optimized_automatic_collection_preserves_live_roots() {
    if !navascript_driver::build::optimized_native_tools_available() {
        return;
    }
    run_gc_stress_test("gc-stress-release", &["--release"]);
}

fn gc_pressure_expected_output() -> &'static str {
    "65536\n12000000\nheld\nbeta\nalpha\nboxed\nkept\n3\ntrue\nboxed\nlambda\nstart!\nstart!!\ntrue\n"
}

fn run_gc_pressure_test(name: &str, extra: &[&str]) {
    let Some(binary) = compile("gc_pressure.ns", name, extra) else {
        return;
    };
    let output = Command::new(&binary)
        .output()
        .expect("run gc pressure program");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        gc_pressure_expected_output()
    );
    let _ = std::fs::remove_file(binary);
}

#[test]
fn automatic_collection_preserves_live_object_graphs() {
    run_gc_pressure_test("gc-pressure-debug", &[]);
}

#[test]
fn optimized_automatic_collection_preserves_live_object_graphs() {
    if !navascript_driver::build::optimized_native_tools_available() {
        return;
    }
    run_gc_pressure_test("gc-pressure-release", &["--release"]);
}
