> **AI agent instructions (organization-wide):** Before working on code, issues, or pull requests, read and follow the [organization `AGENTS.md`](https://github.com/atto-lang/.github/blob/main/AGENTS.md), including its **merge-first stealth-development policy**. Honor any repository-local `AGENTS.md`, explicit holds, and GitHub-enforced rules.

# atto-source.c

Planned AttoLang backend that lowers checked typed IR to portable C11, built by gcc, clang, tcc or CompCert. **Repository bootstrap only:** no compiler, runtime or verification claim is implied by this README.

## Backend design role

**Reach and verifiability — C11 emission.** atto-source.c targets any chip with a C11 compiler and, through CompCert, a formally verified C-to-assembly step. It does not compete with [atto-source.llvm](https://github.com/atto-lang/atto-source.llvm) on peak throughput or with [atto-source.cranelift](https://github.com/atto-lang/atto-source.cranelift) on compile latency.

## Canonical AttoLang naming and specification

- **Normative contract:** [atto-spec](https://github.com/atto-lang/atto-spec). Specification targets are not claims of executable support in this backend.
- **Guest parity:** [atto-platform-conformance](https://github.com/atto-lang/atto-platform-conformance) and [atto-compilers-parity-testing](https://github.com/atto-lang/atto-compilers-parity-testing). Pin exact source tree and toolchain; report `passed`, `failed`, `unsupported` or `not executed`.
- **Shared and target requirements:** [atto-common-source](https://github.com/atto-lang/atto-common-source) and [atto-target-profiles](https://github.com/atto-lang/atto-target-profiles).

## Development status

This repository was empty when this README was authored. Implementation arrives through reviewed pull requests with executed evidence.
