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
AMD64 Rust toolchain's rust-lld. Install `libsimavr-dev` and `mspdebug` for
direct CPU simulation of ATmega328P and MSP430 small-model code. Both use
the same vectors as AMD64, with a fresh simulator for each case. Inputs
come from RAM at 0x200. The runner checks all eight output bytes and a
separate status byte. A panic must leave the output sentinel intact.
A breakpoint at the completion function bounds each run together with
a host timeout. AVR also has an instruction cycle limit.

The linker receives no standard libraries. These synthetic images start
at a test entry without board startup or a reset vector. Do not flash them.
