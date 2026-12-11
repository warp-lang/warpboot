<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/warp-lang/.github/main/profile/warp-logo-white.svg">
    <img src="https://raw.githubusercontent.com/warp-lang/.github/main/profile/warp-logo.svg" alt="Warp" width="260">
  </picture>
</p>

# warpboot

The bootstrap compiler for [Warp](https://github.com/warp-lang/warp), written in Rust.

Warp is a statically typed, compiled language designed to be written mostly by AI agents working in parallel and reviewed by humans. `warpboot` is the smallest thing that can run Warp: it implements the [toolchain contract](https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md) for the subset of the language that [`warpc`](https://github.com/warp-lang/warpc) needs, so that `warpc` can be written in Warp and then build itself.

**Status: not started.** There is no code yet — no parser, no checker, no evaluator.

## Why this repository exists

Writing the first compiler in Warp leaves nothing to build it with, and writing `warpc` in Rust permanently would leave the compiler as the one large Warp program never written in Warp. So: a small Rust compiler, a `warpc` written in Warp, and this one frozen once it has done its job. The reasoning, the alternatives, and what would reverse the decision are in [decision 0001](https://github.com/warp-lang/warp/blob/main/docs/decisions/0001-bootstrap-compiler-in-rust.md).

## What it has to do

Only enough Warp to express a compiler:

- parse Warp into the canonical tree, and print it back,
- apply structural patches and expose them over the contract,
- check: names, types, effects, contracts,
- report diagnostics as the contract's objects, with stable codes and machine-applicable fixes,
- evaluate Warp, so `warpc` runs.

Everything beyond that is out of scope until `warpc` needs it, and a feature `warpc` does not need is a feature this repository does not want.

## How it relates to the other repositories

- The specification, the syntax rules, the contract, and the corpus live in [warp-lang/warp](https://github.com/warp-lang/warp).
- This repository records the specification commit it implements against in `SPEC.lock`, and CI checks out exactly that commit.
- While both implementations exist, both run the corpus and their contract objects are compared exactly. `warpboot` is the reference until `warpc` passes corpus parity, and `warpc` is the reference after — at which point this repository is frozen except for fixes that restore parity.

All of that is defined, once, in [how the repositories work](https://github.com/warp-lang/warp/blob/main/docs/repositories.md).

## Contributing

Every change starts as an issue and lands as its own pull request that closes it. Read [AGENTS.md](AGENTS.md) before opening either.
