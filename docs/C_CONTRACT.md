# Emitted C contract (M0)

attoc-c emits strict C11 with no undefined behaviour for any input it accepts. The rules below apply to every generated translation unit. A construct that can't meet them is rejected with `E_C_UNSUPPORTED`.

| Rule | M0 status |
| --- | --- |
| Generated code includes only `atto_rt.h`, which includes only `<stdint.h>` and `<stddef.h>` | Implemented; checked by `tests/emit.rs` |
| Fixed-width types only: `int` is `int64_t`, `bool` is `int32_t` holding 0 or 1 | Implemented |
| Signed `+ - *`, unary `-` and `/` only through `atto_add64`, `atto_sub64`, `atto_mul64`, `atto_neg64` and `atto_div64` | Implemented |
| Every subexpression with an effect gets its own temporary, emitted left to right | Implemented; checked by `tests/corpus/call_order.atto` |
| `And` and `Or` evaluate the second argument only when the first doesn't decide; `Xor` always evaluates both | Implemented; checked by `tests/llvm_only/bool_builtins_lazy.atto` |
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

## Library units

`attoc-c --emit=c-library --unit <layer/name> --header <name.atto.h>` compiles one unit without `main`. `tests/library.rs` checks these rules:

- Each `pub fnc` gets the external symbol `atto_<unit with _ for />_<name>`. Everything else stays `static`.
- `int` is `int64_t` and `bool` is C `bool`, so a caller's value is 0 or 1 before guest code sees it.
- The unit includes the generated `.atto.h`. A type or parameter count that differs is a C compile error, and `-Wmissing-prototypes -Werror` also rejects an export the header lacks.
- A public declaration that is not a plain `int`/`bool` function is rejected, never left out. So are `main`, overloads and units that print.
- The client owns `main`. Build `runtime/atto_rt.c` with `-DATTO_RT_NO_MAIN`. A panic still writes `PANIC:<code>` and exits the whole process with status 101.

## Comparison with LLVM native output

`tests/llvm_parity.mjs` compares stdout and how the program ended with binaries built by `oreslang-llvmc`. Its exit protocol differs from ours, so the comparison has limits:

- **Overflow** there is `llvm.trap`: a signal with no panic code. The test requires a trap wherever attoc-c panics, but only the guest Wasm comparison checks the code.
- **Main's result** there is the exit status. Values outside 0 to 255 become 1, so the test fails any corpus program whose result is 1 or out of range instead of guessing.
- **Output before a trap** can be lost there, because the runtime prints from a writer thread that the trap doesn't drain. The test links `tests/support/llvm_trap_flush.c`, which drains it and then lets the original signal end the process.
