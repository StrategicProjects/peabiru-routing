# Contributing to peabiru

Contributions are welcome: bug reports, pairs of points peabiru routes
wrongly, feeds it cannot read, fixes, documentation, examples with the
open data of your city.

The project is run in the spirit Brian Kernighan describes in *UNIX: A
History and a Memoir*: small pieces that do one thing, work done in the
open, and frank criticism of the code among people who respect each
other. The [code of conduct](CODE_OF_CONDUCT.md) says what that means
here. A suspected vulnerability is reported privately, as
[SECURITY.md](SECURITY.md) describes, not in a public issue.

## Before you write code

- **A bug or a wrong result**: open an issue with the smallest call that
  shows it, on the sample networks shipped with the packages if it can
  be shown there, or with a link to the `.pbf` and the GTFS feeds
  otherwise. If you have it, add what r5r returns for the same call.
- **A fix**: a pull request is enough.
- **Anything that adds or changes public API** (the Rust crate, the R,
  Python or JavaScript packages), a command-line option, an output
  column or a default: open an issue first. These are discussed before
  they are written, because the packages mirror each other and a change
  in one has to land in all of them.

## Sending a pull request

1. Fork the repository and branch off `main`.
2. Make the change in small commits, one subject each. A fix comes with
   a test that fails without it.
3. Run the checks below and open the pull request against `main`. The
   template asks what changed, which checks ran and where the code came
   from.
4. CI runs the same checks on Linux, macOS and Windows, plus the build
   at the minimum supported Rust version (1.81), the public API
   snapshot of `peabiru-core`, the tests of the R, Python and JavaScript
   packages, and the comparison with r5r 2.5.0 on the three systems.
   Review usually asks for the measurement behind a claim: the call,
   and what peabiru returned before and after.

## What a pull request has to pass

CI runs these; run the ones your change touches before you push.

```sh
cargo fmt --all --check                       # also in js/, mobile/ and r/src/rust, which are outside the workspace
cargo clippy --all-targets -- -D warnings
cargo test --release
python3 tools/third_party_notices.py --check  # licence notices of the linked crates
python3 tools/check_differences.py            # the pages of differences agree between packages
bash tools/public_api.sh                      # public API of peabiru-core (needs cargo-public-api)

R CMD INSTALL r && Rscript -e 'testthat::test_local("r")'
(cd python && maturin develop --release && python -m pytest)
sh js/build.sh && node --test js/tests/*.test.mjs
bash mobile/build-ios.sh && bash mobile/make-networks.sh && swift test --package-path mobile/swift  # needs Xcode
```

The comparison with r5r needs Java 21 and the r5r package:
`Rscript tools/r5r_parity.R`.

## Rules of the project

- **One engine.** Everything is computed in `peabiru-core`; the
  packages check arguments and shape tables. A feature exists in R,
  Python and JavaScript with the same name, arguments and columns, or
  the page of differences of each package says why not.
- **Results that have a reference are checked against it.** Travel
  times, accessibility, itineraries, fares and isochrones are compared
  with r5r 2.5.0, value by value, in `bench/compare/`. A change that
  moves one of them is either a bug or a deliberate difference, and a
  deliberate difference is documented (`<!-- diff:id -->` markers in the
  comparison pages).
- **Results without a reference are checked by other means**: brute
  force on small cases, reduction to a function that is already
  checked, and the same answer from the three packages.
- **Same input, same output.** Results do not depend on the number of
  threads; anything random takes a seed. Where an upstream behaviour
  varies between machines, peabiru picks one answer and warns, and the
  few results that still depend on the system (the order in which a
  directory lists its feeds) are documented.
- **Nothing is ignored silently.** An argument or an input that
  peabiru cannot honour is an error that says so.
- **A claim of speed comes with its script.** The benchmarks of the
  site are produced by `bench/site/run.py`; optimisations keep the
  output identical, byte for byte.
- **Dependencies are few.** Each crate added to the core has to build
  on Rust 1.81 and for `wasm32`, is vendored into the CRAN tarball and
  listed in the licence notices: say why it is needed.
- Everything published is in English; R code is ASCII; rustdoc on every
  public item; documentation describes what peabiru does in its own
  terms, with comparisons kept to the comparison pages.
- Small commits, one subject each.

## Licences and the origin of code

Your contribution is licensed under the MIT licence
([`LICENSE-MIT`](LICENSE-MIT)), like the rest of peabiru.

peabiru began as a port of other people's code, so the origin of every
piece matters:

- If you port from an upstream source, say which file and which release
  in the pull request, and add its notice to
  [`LICENSE-THIRD-PARTY`](LICENSE-THIRD-PARTY). The upstream licence has
  to be compatible with MIT (R5 and r5r are MIT; commons-math is
  Apache-2.0).
- **Do not port, or write while reading, GPL, LGPL or AGPL code.** Many
  routing and transit tools are under those licences. Algorithms taken
  from papers are welcome: cite the paper, with its DOI, in the rustdoc
  and in the function's help.
- Data shipped with the packages (sample networks, grids) needs a
  licence that allows redistribution, and its attribution in the
  notices.
- If an AI tool wrote part of the change, you are still its author:
  read it, test it, and be ready to explain it.
