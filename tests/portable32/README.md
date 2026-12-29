# Checked integer execution matrix

Run `cargo build --locked`, install the versions from the portable32 CI job,
then run `python tests/portable32/check.py` on Linux AMD64 with GCC and Node.

The emitter runs once. The test prints the SHA-256 of its output. GCC builds
the native AMD64 reference with the default checked builtins and UBSan.
Zig compiles the same C with ATTO_SOFT_I64 for Cortex-M4, AArch64, RV32,
RV64 and WASM32. Unicorn executes the four ELF targets and Node runs WASM.
The checks cover little-endian ABIs only. The CI job keeps its original name.

The guest entry must return 42. The generated calc function runs addition,
subtraction, multiplication and division by three using volatile inputs.
For unrestricted division the harness calls the helper directly because
the frontend requires a statically safe divisor. Both paths compare values
and M0 panic codes with an exact Python oracle. This does not qualify
ordinary typed error handling, physical hardware or real-time behavior.

The same run requires Clang 19 (override with `ATTO_CLANG`) and the Linux
AMD64 Rust toolchain's rust-lld. It also links the emitted C for AVR
ATmega328P and the MSP430 small model. A public entry keeps the operands
and operation dynamic. The linker receives no standard libraries. CI checks
the alignment, ELF machine, entry and symbols. These synthetic images have
a panic sink and no reset vector or board startup. They are link evidence
only. Do not flash them.
