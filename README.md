<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/warp-lang/.github/main/profile/warp-logo-white.svg">
    <img src="https://raw.githubusercontent.com/warp-lang/.github/main/profile/warp-logo.svg" alt="Warp" width="240">
  </picture>
</p>

<p align="center">
  <a href="https://github.com/warp-lang/warpboot/actions/workflows/ci.yml"><img src="https://github.com/warp-lang/warpboot/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
</p>

# warpboot

`warpboot` is the bootstrap compiler for [Warp](https://github.com/warp-lang/warp): the Rust implementation that runs [`warpc`](https://github.com/warp-lang/warpc) until `warpc` can build itself.

**Status: building.** The lexer, parser, printer, `check`, the corpus harness, item identity, patches, and the structural merge check are in, and the tests each carries pass; name resolution, type checking, and evaluation are not. The [roadmap](https://github.com/warp-lang/warp/blob/main/docs/roadmap.md) names each milestone and the criteria it exits on.

## Start here

| Read | What it covers |
| --- | --- |
| [The toolchain contract](https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md) | What this compiler answers, over the command line and over `serve`. |
| [The grammar](https://github.com/warp-lang/warp/blob/main/docs/grammar.md) | The syntax the parser accepts and the tree the printer reproduces. |
| [The corpus](https://github.com/warp-lang/warp/blob/main/docs/corpus.md) | How a case is written, and how it is compared. |
| [How the repositories work](https://github.com/warp-lang/warp/blob/main/docs/repositories.md) | The pin in `SPEC.lock`, the parity rule, and what a merge requires. |
| [Decision 0001](https://github.com/warp-lang/warp/blob/main/docs/decisions/0001-bootstrap-compiler-in-rust.md) | Why this compiler is in Rust, and when it stops changing. |
| [AGENTS.md](AGENTS.md) | The rules a change here follows. |

## What works today

The command line answers `version`, `help`, `check`, `corpus`, `coverage`, `merge-check`, and `serve`.

```
$ target/debug/warpboot check target/spec/examples/arithmetic
ok: 5 items checked, 0 diagnostics, 0 incomplete
```

`target/spec` in that command is the specification checked out at the commit in `SPEC.lock`, which is what CI does. `check` reports the diagnostics in a file or a tree. `corpus` compares a directory of cases to their expected files and exits non-zero on the first difference. `coverage` asks whether every `1xxx`, `2xxx`, `3xxx`, and `4xxx` code in the pinned specification's catalog either has a case in its corpus or is named in `coverage-baseline.json` with the reason it has none; a code with no case that the baseline does not name fails, and so does a baseline entry whose code has gained a case, so the file cannot rot; an empty baseline is milestone 6's first exit criterion. `merge-check` asks whether a merge is the merge of the two trees it joined, and `serve` speaks the contract's handshake and the same question over stdin and stdout.

The gates every change passes are the jobs in [ci.yml](.github/workflows/ci.yml): format, lint, build, and the suite without the corpus; the corpus at `SPEC.lock`; and the structural merge check. Locally, with the pinned specification checked out at `spec`:

```
cargo fmt --all --check
cargo clippy --all-targets --all-features -- -D warnings
cargo build --all-targets
cargo test --all-targets -- --skip requires_spec_
./target/debug/warpboot corpus spec/examples
./target/debug/warpboot corpus spec/tests
./target/debug/warpboot coverage spec
WARPBOOT_SPEC=spec cargo test --all-targets
```

The `--skip requires_spec_` is the corpus: a test that reads it is named `requires_spec_…`, so a new one fails in the job with no `warp` checkout until it carries the prefix, and `WARPBOOT_SPEC` names the checkout that runs it. A separate job checks that `SPEC.lock` names a commit that exists; the merge job re-derives the merge GitHub made and compares it to the tree the merge holds.

`coverage` reads the catalog from the specification checked out at `SPEC.lock` and the baseline committed beside it, `coverage-baseline.json` (`--baseline <file>` compares against another). A pin that predates `docs/diagnostics.json` cannot be asked which codes there are, and the check prints that it is skipped and why rather than passing quietly.

## License

MIT. See [LICENSE](LICENSE).
