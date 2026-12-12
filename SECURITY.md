# Security policy

## Reporting a vulnerability

Use GitHub's private reporting: on the repository's **Security** tab,
choose **Report a vulnerability**
(<https://github.com/StrategicProjects/peabiru-routing/security/advisories/new>).
The report is visible only to you and to the maintainers. If you prefer
e-mail, write to <leite@castlab.org>. **Do not open a public issue** for
something you believe is a vulnerability.

Include the smallest input that shows the problem (a `.pbf`, a GTFS
feed, a raster, a call sequence), the package and version, and what
happens. A crash or a hang needs nothing more than the input that
causes it.

You will get an acknowledgement within a week. peabiru is maintained by
a small group, so a fix can take longer than that; you will be told what
the plan is, and you will be credited in the release notes unless you
prefer not to be. Please give the fix a chance to be released before
you publish the details.

## Supported versions

Only the latest release of each package receives fixes:

| Package | Where |
|---|---|
| `peabiru-core`, `peabiru-cli` | crates.io |
| `peabiru` (Python) | PyPI |
| `peabiru` (JavaScript, WebAssembly) | npm |
| `peabiru` (R) | the `r-package` branch of this repository |

A fix is released as a new version; old versions are not patched.

## What counts

peabiru reads files written by other people: OpenStreetMap extracts
(`.pbf`), GTFS feeds (`.zip`), elevation rasters (GeoTIFF), fare
structures. A malformed file should yield an error that names the file,
not a crash.

A report is a security matter when an input, or a sequence of calls
through a public API, makes peabiru:

- panic, abort, overflow the stack or loop without bound while reading
  a file;
- use memory or time out of proportion to the size of the input while
  reading it (a compressed entry that expands without limit, a declared
  size that is trusted);
- read or write memory it should not;
- read a file the caller did not name, or write outside the directory
  the caller gave (`output_dir`, the names of the files written from
  point ids).

Problems in the release process count too: the build and publishing
workflows, the published artefacts.

## What does not

- **A wrong travel time, a missing route, a result that differs from
  another engine.** That is a bug, and often an interesting one: open a
  normal issue with the call.
- **A query that is slow or uses much memory because it is large.** A
  matrix of a million pairs, or a departure window of a whole day, costs
  what it costs; the caller sets the limits of a run (`n_threads`,
  cancellation, the time limits of the host).
- **A feed that peabiru refuses.** Feeds with errors of high priority
  are refused on purpose; `get_gtfs_errors()` lists them.
- Vulnerabilities in R5 or r5r themselves. peabiru shares no code with
  either at run time.

## Dependencies

The packages link only crates under permissive licences; the notices of
each binary are checked on every push
(`tools/third_party_notices.py --check`). The PyPI and npm packages are
published from CI by trusted publishing, without long-lived tokens, and
each upload waits for a maintainer's approval.
