//! Host tests of the emitter's own contract. These do not execute guest code;
//! guest behaviour is covered by tests/parity.mjs.

const SCALAR: &str = "fnc add(int a, int b): int { return a + b; }\n\
                      pub fnc main(): int { stdio.println(add(1, 2)); return 0; }";

#[test]
fn output_is_deterministic() {
    let a = atto_c::compile_to_c(SCALAR).unwrap();
    let b = atto_c::compile_to_c(SCALAR).unwrap();
    assert_eq!(a, b);
}

#[test]
fn output_uses_only_the_runtime_header_and_checked_math() {
    let c = atto_c::compile_to_c(SCALAR).unwrap();
    let includes: Vec<&str> = c.lines().filter(|l| l.starts_with("#include")).collect();
    assert_eq!(includes, ["#include \"atto_rt.h\""]);
    assert!(c.contains("atto_add64(v0, v1)"), "signed + must go through the checked helper:\n{c}");
    assert!(!c.contains("({"), "no GNU statement expressions:\n{c}");
    assert!(!c.contains("__builtin"), "builtins live only in atto_rt.h:\n{c}");
}

#[test]
fn unsupported_constructs_fail_closed() {
    for src in [
        "pub fnc main(): int { let x = 1.5; stdio.println(x); return 0; }",
        "pub fnc main(): int { let s = \"abc\"; stdio.println(s); return 0; }",
    ] {
        let err = atto_c::compile_to_c(src).expect_err(src);
        assert_eq!(err.code, "E_C_UNSUPPORTED", "{src}: {err}");
    }
}

#[test]
fn frontend_errors_pass_through_unchanged() {
    let err = atto_c::compile_to_c("pub fnc main(): int { return }").unwrap_err();
    assert_ne!(err.code, "E_C_UNSUPPORTED");
}

#[test]
fn module_rules_come_from_the_shared_frontend() {
    let module = "define module foo.bar { fnc hidden(): int { return 1; } pub fnc one(): int { return 1; } }\n";
    for (main, code) in [
        ("return foo.bar.hidden();", "E_PRIVATE"),
        ("let foo = 1; return foo.bar.one() + foo;", "E_MODULE_PATH_AMBIGUOUS"),
    ] {
        let err = atto_c::compile_to_c(&format!("{module}pub fnc main(): int {{ {main} }}")).expect_err(main);
        assert_eq!(err.code, code, "{main}: {err}");
    }
}
