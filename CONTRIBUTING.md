# Contributing to jsonapi_core

Thanks for your interest in improving `jsonapi_core`. This guide covers how to
build, test, and submit changes.

## Prerequisites

- Rust **1.94.1+** (the crate's MSRV) and the **2024 edition**.
- No other system dependencies — the crate is pure Rust.

## Building and testing

```sh
# Build the whole workspace
cargo build --workspace

# Run the full test suite (unit, integration, doc, and compile-fail tests)
cargo test --workspace --all-features

# The crate must also work with the derive feature off
cargo test -p jsonapi_core --no-default-features
# jsonapi_openapi must also work with its atomic-ops feature off
cargo test -p jsonapi_openapi --no-default-features

# Benchmarks (Criterion)
cargo bench -p jsonapi_core --bench serde_hot_path
```

Compile-fail tests use [`trybuild`]. If you change the derive macro's
diagnostics, refresh the expected output with `TRYBUILD=overwrite cargo test`.

## Before you open a PR

All of the following must pass — CI enforces them:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo test --workspace --all-features
# Each library on its own default features (the workspace run unifies features)
for c in jsonapi_core jsonapi_http jsonapi_axum jsonapi_openapi; do cargo test -p $c; done
cargo test -p jsonapi_axum --features sqlx,anyhow,validator,atomic-ops,testing,uuid
cargo test -p jsonapi_core --no-default-features
cargo test -p jsonapi_openapi --no-default-features
SKIP_TRYBUILD=1 cargo +1.94.1 test --workspace --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features

# Every feature and pairwise combination compiles on its own
cargo hack --workspace --feature-powerset --depth 2 --no-dev-deps check

# Dependency policy and advisories
cargo deny --all-features check bans licenses sources
cargo audit --deny warnings

# The guide under docs/ (mdbook and mdbook-linkcheck)
mdbook-linkcheck --standalone docs && mdbook build docs
# The guide's Rust blocks, compiled as doctests of the acceptance crate
cargo test -p acceptance --doc

# The crate examples that assert their own output
cargo run -p jsonapi_http --example tower_service
cargo run -p jsonapi_openapi --example openapi_spec
cargo run -p jsonapi_openapi --example openapi_spec --features atomic-ops
```

The `sqlx` line runs without `debug-errors` so the no-leak tests are
active; the MSRV line skips the trybuild snapshots, which are not maintained
for 1.94.1 diagnostics.

If you change `examples/` or a library crate, also run the examples
checks. The showcase workspace:

```sh
cd examples && cargo fmt --check && cargo clippy -p jsonapi-showcase-backend -p jsonapi-showcase-resources --all-targets -- -D warnings && cargo test -p jsonapi-showcase-backend && cargo test -p jsonapi-showcase-frontend --lib
```

The showcase frontend (needs the `wasm32-unknown-unknown` target, `trunk` and
`wasm-bindgen-cli`):

```sh
cd examples
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner cargo test -p jsonapi-showcase-frontend --target wasm32-unknown-unknown --test frontend_wasm
(cd frontend && trunk build)
cargo clippy -p jsonapi-showcase-frontend --target wasm32-unknown-unknown --all-targets -- -D warnings
```

The Laravel example, which is its own workspace on Rust 1.99:

```sh
cd examples/laravel && cargo +1.99 fmt --check && cargo +1.99 clippy --all-targets -- -D warnings && cargo +1.99 test
```

`examples/justfile` has a `check-all` recipe for the showcase checks. CI also
runs `cargo audit --deny warnings` in `examples/` (ignoring `RUSTSEC-2024-0436`,
the unmaintained `paste`, which only the frontend reaches through leptos) and
in `examples/laravel`.

The release workflow also runs `cargo package --workspace --no-verify
--exclude acceptance --exclude consumer_check` and `cargo semver-checks` against the last
published version of the line being released (skipped for `openapi-v0.1.0`,
which has no published baseline). Run it when you change public API:

```sh
cargo semver-checks -p jsonapi_core --baseline-rev v1.0.0                       # core line
cargo semver-checks -p jsonapi_http -p jsonapi_axum --baseline-rev http-v0.4.0  # HTTP line
cargo semver-checks -p jsonapi_openapi                                          # OpenAPI line
```

The proc-macro crates (`jsonapi_core_derive`, `jsonapi_openapi_derive`) have
no rustdoc JSON for `cargo semver-checks` to compare, so they are not listed.
Skip the OpenAPI line until openapi 0.1.0 is published: it has no baseline
yet. Use the last published tag of the line as `--baseline-rev`.

New behaviour needs test coverage, and public items need rustdoc. The root
`Cargo.toml` sets `[workspace.lints]` that every crate inherits with
`[lints] workspace = true`: `missing_docs` and `rustdoc::broken_intra_doc_links`
are denied, so an undocumented public item or a broken doc link fails the
build. The lint also applies to integration tests, examples and benches: start
each file with a `//!` line, and put it above any `#![cfg(...)]`, or the doc is
dropped when that cfg is off.

## Commit and branch conventions

- Commits follow [Conventional Commits]: `type(scope): description`
  (`feat`, `fix`, `docs`, `refactor`, `test`, `perf`, `chore`, `ci`, …).
  Breaking changes use a `!` (e.g. `refactor!: rename ...`).
- Keep each commit a single logical change so `git bisect` stays useful.
- Branch names: `type/short-description` (e.g. `feat/cursor-pagination`).
- Do not bypass commit hooks with `--no-verify`.

## Versioning

The workspace has three release lines, each released under its own tag:

- **Core (1.x)** — `jsonapi_core`, `jsonapi_core_derive` and
  `jsonapi_core_validation`, versioned together via
  `workspace.package.version` and tagged `v<version>`.
- **HTTP (0.x)** — `jsonapi_http` and `jsonapi_axum`, versioned in their own
  `Cargo.toml` files and tagged `http-v<version>`.
- **OpenAPI (0.x)** — `jsonapi_openapi` and `jsonapi_openapi_derive`,
  versioned in their own `Cargo.toml` files and tagged `openapi-v<version>`.
  `jsonapi_openapi` pins the derive crate to an exact version.

Members depend on each other, and on external crates that two or more members
share, through `[workspace.dependencies]` in the root `Cargo.toml`
(`foo.workspace = true`). That table holds each sibling's path and version
requirement, including the exact `=` pins on `jsonapi_core_derive`,
`jsonapi_core_validation` and `jsonapi_openapi_derive`: bump those with their
line's version. `jsonapi_core` is declared with `default-features = false`, so
a member that needs the derive asks for `features = ["derive"]`.

The root `README.md` is the repository landing page; each crate's own
`README.md` is its crates.io page. Use absolute links in crate READMEs, and pin
links into a crate directory to a release tag.

See the [versioning policy](README.md#versioning-policy) for what counts as
public API and the MSRV policy. Add a `CHANGELOG.md` entry for any
user-visible change, under `[Unreleased]` for the core line,
`[http-Unreleased]` for the HTTP line, or `[openapi-Unreleased]` for the
OpenAPI line. Name the crate and lead with what a
user can now do.

## Adding a crate

The CI `layout` job (`python3 .github/scripts/check_layout.py`) enforces the
starred items. Run it locally before opening the PR.

1. \* **Location and name.** `crates/jsonapi_<thing>/`, with the package name
   equal to the directory name and underscores. A proc-macro companion is
   `crates/jsonapi_<thing>_derive/`, re-exported by its parent.
2. \* **Release line.** Add the crate to exactly one line in `release.yml`'s
   `case` block, in publish order, and to the release lines in this file, the
   CHANGELOG preamble and the root README (crates table and "Release lines").
   A new line also needs its tag pattern, a `## [<line>-Unreleased]` CHANGELOG
   section, the prefix in the `github-release` job, and a semver-checks step
   that skips the line's first release.
3. \* **Manifest.** `edition`, `rust-version`, `license` and `repository` as
   `.workspace = true`; `[lints] workspace = true`; `description`,
   `documentation = "https://docs.rs/<name>"` and `readme = "README.md"`. Set
   `version` explicitly unless the crate is on the core line. Add
   `[package.metadata.docs.rs]` like the other crates, and
   `exclude = ["tests/**"]` if it has a `tests/` directory.
4. \* **Dependencies.** Declare the crate in the root `[workspace.dependencies]`
   (path and version) and depend on siblings with `workspace = true`, never
   with a `path` of your own.
5. \* **Files.** A crate `README.md` with absolute links, compiled as doctests
   through a `#[cfg(doctest)]` include like `jsonapi_core`'s. `LICENSE-APACHE`
   and `LICENSE-MIT` symlinks to `../../LICENSE-*`.
6. **Toolchain.** A crate that needs a newer Rust than the workspace MSRV must
   not be a workspace member: give it its own workspace, like
   `examples/laravel`.
7. **Tests and docs.** Integration tests in `crates/<name>/tests/` (each file
   starting with `//!`); cross-crate scenarios in `crates/acceptance/tests/`.
   A guide chapter goes in `docs/`, `docs/SUMMARY.md` and the doctest harness
   in `crates/acceptance/src/lib.rs`.
8. **CI.** Add the crate to the per-crate default-features loop in `ci.yml`
   and in "Before you open a PR" above. `examples.yml` already watches
   `crates/**`.

## Releasing

1. In one commit, rename `[Unreleased]` to `[1.1.0] — YYYY-MM-DD`,
   `[http-Unreleased]` to `[http-0.5.0] — YYYY-MM-DD` and
   `[openapi-Unreleased]` to `[openapi-0.1.0] — YYYY-MM-DD`, using the publish
   date (adjust the versions for later releases). Drop the "Changes for ..."
   lead-ins and the openapi "rename this heading" note. Re-add empty
   `[Unreleased]`, `[http-Unreleased]` and `[openapi-Unreleased]` headings
   above them.
2. Point the Unreleased footer references at the new tags. For example,
   `[openapi-Unreleased]` becomes `compare/openapi-v0.1.0...HEAD`, and
   `[openapi-0.1.0]` stays a `tree/openapi-v0.1.0` link.
3. Update the supported-versions table in `SECURITY.md` so each line names the
   version being released (for example `latest 1.x (1.2)`), and add a row for
   a new line. Commit it with the CHANGELOG change.
4. Push `vX.Y.Z` and wait for its publish job to finish. The HTTP and OpenAPI
   lines depend on the new core version being on crates.io.
5. Then push `http-vX.Y.Z` and `openapi-vX.Y.Z`. They are independent of each
   other.
6. Check that each GitHub release body came from the CHANGELOG (no fallback
   warning in the `github-release` job).

## Reporting security issues

Please do **not** open a public issue for security vulnerabilities — see
[SECURITY.md](SECURITY.md).

[`trybuild`]: https://docs.rs/trybuild
[Conventional Commits]: https://www.conventionalcommits.org/
