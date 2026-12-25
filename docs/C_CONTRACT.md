# Emitted C contract (M0)

attoc-c emits strict C11 with no undefined behaviour for any input it accepts. The rules below apply to every generated translation unit. A construct that can't meet them is rejected with `E_C_UNSUPPORTED`.

| Rule | M0 status |
| --- | --- |
| Generated code includes only `atto_rt.h`, which includes only `<stdint.h>` and `<stddef.h>` | Implemented; checked by `tests/emit.rs` |
| Fixed-width types only: `int` is `int64_t`, `bool` is `int32_t` holding 0 or 1 | Implemented |
| Signed `+ - *`, unary `-` and `/` only through `atto_add64`, `atto_sub64`, `atto_mul64`, `atto_neg64` and `atto_div64` | Implemented |
| Every subexpression with an effect gets its own temporary, emitted left to right | Implemented; checked by `tests/corpus/call_order.atto` |
| No GNU extensions (statement expressions, builtins outside `atto_rt.h`) | Implemented; compiled with `-std=c11 -pedantic-errors -Werror` |
| Loops lower to `for (;;)` with `break`, and `continue` lowers to `goto` a label before the update | Implemented |
| Output is a pure function of the source | Implemented; checked by `tests/emit.rs` |
| `#line` directives pointing at `.atto` source | Not yet: the typed IR carries no source spans |
| One translation unit per module, with mangled symbols | Partial: one unit per program; functions are `static atto_fn<i>_<name>` |

## Checked arithmetic

`atto_rt.h` has two forms of the overflow helpers, and they give identical results:

- **builtin** on gcc and clang (`__builtin_*_overflow`);
- **portable** range checks on tcc, CompCert, or anywhere `ATTO_PORTABLE_CHECKED` is defined.

CI runs the parity corpus in both forms.

## Panic and result protocol

Panic codes match the guest Wasm ABI `atto.browser.guest.v2`: 1 is integer overflow and 2 is division by zero. The hosted runtime (`runtime/atto_rt.c`) writes one of these to stderr as its last line:

- `RESULT:<main result>`, then exit status 0;
- `PANIC:<code>`, then exit status 101, with stdout flushed first.

`tests/parity.mjs` compares stdout and that status line with the reference guest Wasm, compiled from the same source by the same frontend.
