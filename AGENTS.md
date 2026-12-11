# AGENTS.md

Instructions for agents (and humans) working in the `warpboot` repository: the Rust bootstrap compiler for Warp.

Read this file before you do anything else. How this repository works with [warp-lang/warp](https://github.com/warp-lang/warp) and [warp-lang/warpc](https://github.com/warp-lang/warpc) — how a cross-repository change is sequenced, how `SPEC.lock` pins the specification, where the corpus lives, and what a merge requires — is defined in [warp-lang/warp's repositories document](https://github.com/warp-lang/warp/blob/main/docs/repositories.md).

## The one rule everything else follows

**Every change gets its own issue and its own pull request, and the pull request must close the issue.**

That means:

1. **Find or file an issue first.** Search this repository's GitHub issues for one that already covers the work. If there is one, use it and say so. If there is not, open one before you write any code, and describe the symptom and the expected behavior, not the implementation.
2. **One issue, one PR.** Do not bundle unrelated fixes into a PR because you noticed them along the way. File a separate issue for each one and leave it for its own PR.
3. **Every PR closes its issue.** Put `Closes #<issue-number>` on its own line in the PR description. A PR without a closing reference is not ready for review.
4. **Never push directly to `main`.** Work on a branch, open the PR, and let it be reviewed and merged.
5. **Do not merge your own PR** unless the owner explicitly asks for that specific merge.

If you are blocked on an issue, say so on the issue and stop. Do not silently widen the scope to route around it.

## Issues

- **Where:** issues are GitHub issues on this repository. File and discuss them there, not in a separate tracker or a file in the repo.
- **Title:** the observable symptom, stated in the present tense, prefixed with its type: "BUG: Printer drops the trailing comma on a broken argument list", not "Fix the printer". The eight types are defined once, in [how the repositories work](https://github.com/warp-lang/warp/blob/main/docs/repositories.md) §7, and a type is also a label (`type/…`).
- **Body:** the exact input, what happens now, what should happen, and the contract section or issue in [warp-lang/warp](https://github.com/warp-lang/warp) that governs it.
- **Scope:** a single, reviewable unit of work. If it needs "and also", it is two issues.
- **Labels:** apply the best-fitting existing label. Do not invent new ones without asking.

## Pull requests

- **Title:** matches the change and repeats its issue's type prefix, e.g. `BUG: Print a trailing comma on broken argument lists`.
- **Description:** `Closes #<n>`, then what changed, which diagnostics or contract objects differ, and how a reviewer can verify it. Include the before and after objects when diagnostics change.
- **Size:** the smallest change that resolves the issue.
- **Checks:** run formatting, the build, and the test suite before opening the PR, and say in the description what you ran and what it printed. The tests that read the corpus need a `warp` checkout: `WARPBOOT_SPEC=<checkout> cargo test --all-targets` runs everything, and without one `cargo test --all-targets -- --skip requires_spec_` runs everything that does not need it. Never claim a check passed that you did not run. A new test that reproduces the issue is part of the fix.

## Bootstrap rules

- **Scope is the product.** This compiler exists to run `warpc`. A feature `warpc` does not need is not built, however small it looks, and "we will need it eventually" is an issue, not a commit. When the work is done, this repository stops changing.
- **Match the other implementation on the corpus.** Two implementations of one contract exist until `warpc` builds itself, and a disagreement on a corpus case is a bug in one of them: `warpboot` is the reference until `warpc` passes corpus parity, and `warpc` is the reference after. Compare contract objects, never rendered messages.
- **Diagnostics are a stable interface.** Every diagnostic has a stable code, a precise span, the expected and found types where they apply, and a machine-applicable edit where the fix can be determined. Adding or changing a code is a breaking change: say so on the issue and in the PR.
- **The same mistake always produces the same message.** No variations by codepath, no wording drift. If two paths can report the same problem, they share one diagnostic.
- **The syntax tree is canonical.** One form, one printer. Do not add a second representation, a normalization pass that changes meaning, or a "be lenient on input" recovery that silently alters the tree.
- **Never guess.** When the spec is silent or ambiguous, raise it on the issue and get a decision. Do not encode a guess in a diagnostic or in acceptance behavior — and do not invent syntax because it is easier to implement than the specified form.
- **Keep the checker incremental by construction.** Dependencies between items are explicit so an edit invalidates only what it touches. Do not add global passes without an issue that says why.
- **Do not add dependencies, move files, or refactor adjacent code inside a change that does not need it.** Those are their own issues and their own PRs.

## Commits

Small, self-contained, and described by what they change. Do not amend or force-push a branch under review unless you are asked to.
