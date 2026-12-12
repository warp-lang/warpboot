//! Milestone 6's second exit criterion: an offered fix stops its own diagnostic.
//!
//! [Contract §6] makes `fix` a promise, and a code that cannot keep it must
//! offer none ([diagnostics.md] §4). [`fixcheck`] is that promise as a property:
//! every diagnostic in a `tests/` case that offers a fix has the fix applied
//! through `patch` against a copy of the case, and the case is re-checked. A fix
//! whose patch is refused, whose code still fires, or which takes a new code
//! with it is named by its case and code, and the run fails.
//!
//! At `SPEC.lock` the property has nothing to run on, and it says so instead of
//! passing: no case under `tests/` offers a fix, because every code the corpus
//! produces is a file's and contract §6 gives a file-level diagnostic no fix.
//! `WARP-E0304` is the first code that will offer one, so the property is
//! skipped under that named reason, and the guard below fails the corpus job the
//! day a case at the pin offers a fix — the skip cannot quietly outlive its
//! reason.
//!
//! Both tests need a specification checkout: `WARPBOOT_SPEC` points at one, and
//! CI's `corpus` job sets it. They carry the `requires_spec_` prefix, so the
//! `check` job runs the rest of the suite without them.
//!
//! [Contract §6]: https://github.com/warp-lang/warp/blob/main/docs/toolchain-api.md
//! [diagnostics.md]: https://github.com/warp-lang/warp/blob/main/docs/diagnostics.md

use std::path::PathBuf;

use warpboot::fixcheck;

fn spec_root() -> PathBuf {
    let Some(root) = std::env::var_os("WARPBOOT_SPEC").map(PathBuf::from) else {
        panic!(
            "WARPBOOT_SPEC is unset, so there is no corpus here and this property has nothing to \
             run on. Point WARPBOOT_SPEC at a `warp` checkout, or run the rest of the suite \
             without them: `cargo test --all-targets -- --skip requires_spec_`"
        )
    };
    let root = root.canonicalize().unwrap_or(root);
    assert!(
        root.join("tests").is_dir(),
        "{} is not a `warp` checkout: it has no `tests/`",
        root.display()
    );
    root
}

#[test]
#[ignore = "no case under `tests/` at SPEC.lock offers a fix: every code the corpus \
            produces is file-level and contract §6 gives a file-level diagnostic none. \
            WARP-E0304 is the first code that will — remove this attribute in the pull \
            request that lands its case (warpboot#77)"]
fn requires_spec_every_offered_fix_stops_its_own_diagnostic() {
    let report =
        fixcheck::run(&spec_root().join("tests")).expect("the property runs over the corpus");

    assert!(
        report.failures.is_empty(),
        "{} of {} offered fix(es) do not stop their own diagnostic:\n{}",
        report.failures.len(),
        report.fixes(),
        report.lines()
    );

    assert!(
        report.fixes() > 0,
        "the property ran with nothing to apply: {}",
        report
            .skipped()
            .expect("a report with no fix says why it had none")
    );
}

#[test]
fn requires_spec_a_case_offering_a_fix_un_ignores_the_property() {
    let root = spec_root().join("tests");
    let report = fixcheck::run(&root).expect("the property scans the corpus");

    let offered = report
        .offered
        .first()
        .map(|offered| format!("{}: {}", offered.case, offered.code))
        .unwrap_or_default();

    assert_eq!(
        report.fixes(),
        0,
        "{offered} offers a fix, so `requires_spec_every_offered_fix_stops_its_own_diagnostic` \
         must stop being skipped: remove its `#[ignore]` and run it (warpboot#77)"
    );
}
