<!-- Thanks for the pull request. CONTRIBUTING.md has the rules; this is the short list. -->

## What and why

<!-- What changes, and the issue it closes, if any ("Closes #123"). -->

## Checks

- [ ] `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test --release` pass
- [ ] The tests of the packages touched pass (R, Python, JavaScript)
- [ ] A fixed bug has a test that fails without the fix
- [ ] A result that changes is either a bug fixed or a deliberate difference, documented in the comparison pages
- [ ] A change to public API, an option, an output column or a default was discussed in an issue first: #
- [ ] The change is in every package it applies to (core, R, Python, JavaScript, command line), or says why not

## Origin of the code

<!-- peabiru began as a port of other people's code, so say where yours comes from. -->

- [ ] Written by me, without reading GPL, LGPL or AGPL sources
- [ ] Ported from an upstream file — named here with its release, and added to `LICENSE-THIRD-PARTY`:
- [ ] From a paper — cited with its DOI in the documentation:
