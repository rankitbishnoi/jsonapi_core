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
cargo test --workspace --all-features
cargo test -p jsonapi_core --no-default-features
cargo test -p jsonapi_openapi --no-default-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features

# Every feature and pairwise combination compiles on its own
cargo hack --workspace --feature-powerset --depth 2 --no-dev-deps check

# Dependency policy and advisories
cargo deny --all-features check bans licenses sources
cargo audit --deny warnings

# The guide under docs/ (mdbook and mdbook-linkcheck)
mdbook-linkcheck --standalone docs && mdbook build docs
```

If you change `examples/` or a library crate, also run the examples
workspace checks:

```sh
cd examples && cargo fmt --check && cargo test -p jsonapi-showcase-backend
```

The release workflow also runs `cargo semver-checks` against the last
published version of the line being released (skipped for `openapi-v0.1.0`,
which has no published baseline). Run it when you change public API:

```sh
cargo semver-checks -p jsonapi_core -p jsonapi_core_derive   # core line
cargo semver-checks -p jsonapi_http -p jsonapi_axum          # HTTP line
cargo semver-checks -p jsonapi_openapi -p jsonapi_openapi_derive  # OpenAPI line
```

New behaviour needs test coverage, and public items need rustdoc — the crate
builds with `#![deny(missing_docs)]`.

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

See the [versioning policy](README.md#versioning-policy) for what counts as
public API and the MSRV policy. Add a `CHANGELOG.md` entry for any
user-visible change, under `[Unreleased]` for the core line,
`[http-Unreleased]` for the HTTP line, or `[openapi-Unreleased]` for the
OpenAPI line. Name the crate and lead with what a
user can now do.

## Reporting security issues

Please do **not** open a public issue for security vulnerabilities — see
[SECURITY.md](SECURITY.md).

[`trybuild`]: https://docs.rs/trybuild
[Conventional Commits]: https://www.conventionalcommits.org/
