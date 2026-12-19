# [RustCrypto]: ctverify

[![crate][crate-image]][crate-link]
[![Docs][docs-image]][docs-link]
[![Build Status][build-image]][build-link]
![Apache2/MIT licensed][license-image]
![Rust Version][rustc-image]
[![Project Chat][chat-image]][chat-link]

`cargo ctverify` checks compiled Rust code for secret-dependent branches and
memory accesses. By default it uses [`cargo-checkct`] to build verification
drivers and run [BINSEC] on the resulting binaries.

## Usage

Install [BINSEC and its dependencies], then install RustCrypto's fork of
[`cargo-checkct`] and `ctverify` with Cargo.

```sh
cargo install --locked --git https://github.com/RustCrypto/cargo-checkct cargo-checkct
cargo install --locked ctverify
```

Put your checks in [`ctverify/driver.rs`](tests/fixtures/ctverify/driver.rs) and
run this from the library root.

```sh
cargo ctverify run
```

If `binsec` is missing from `PATH`, `ctverify` tries the active opam switch
automatically.

`cargo ctverify run` prints one line per check and shows the full log for
failed or inconclusive builds at the end. Use `-v` for raw output or
`--color auto|always|never` to override `CARGO_TERM_COLOR`.

`ctverify` uses `cargo-checkct init` to generate a temporary workspace under
`ctverify/target/` with the library's default features. Put submodules in
`ctverify/driver/`. You can supply your own `ctverify/.cargo/config.toml` and
`ctverify/rust-toolchain.toml`. The generated workspace starts with a copy of
the library workspace's lockfile when present. Cargo resolves any additional
driver dependencies in that copy.

For crate-root items, put module declarations and imports in
`ctverify/prelude.rs`. Relative `#[path]` attributes resolve from that file.
`ctverify/build.rs`, if present, becomes the driver's build script.

An existing `checkct/Cargo.toml` takes precedence. Use `cargo ctverify init`
to create a persistent workspace for custom dependencies.
For a manual `no_std` driver, set `default-features = false` on the `ctverify`
dependency to use just the macros.

## Builds

Optionally add `ctverify/config.toml` next to `driver.rs`.

```toml
default = ["binsec", "wasmcop"]
targets = ["thumbv6m-none-eabi", "x86_64-unknown-linux-gnu"]
opt-level = [0, 3]
overflow-checks = "both"

[build.baseline]

[build.avx2]
targets = ["x86_64-unknown-linux-gnu"]
opt-level = 3
target.x86_64-unknown-linux-gnu.rustflags = ["-C", "target-feature=+avx2"]
```

Bare `cargo ctverify` runs the backends in `default` in order. Choose any
combination of `binsec`, `wasmcop`, and `callgrind`. An empty or omitted list
shows help. Explicit commands and the GitHub Action still run one backend.

Each named build inherits the top-level build settings. Omit the build tables for
a single build. `cargo ctverify run` runs all builds and every combination of
release profile settings. Select one with `--build avx2` or `build: avx2` in CI.

`opt-level` accepts `0`, `1`, `2`, `3`, `"s"`, or `"z"`. Set `overflow-checks` to
`false`, `true`, or `"both"` (shorthand for `[false, true]`). Omitted settings
keep Cargo's defaults and environment overrides.

`targets` replaces the generated target list. Move `build.target` out of
your Cargo config when using it.
`rustflags` applies to all targets, including Wasm. Target-specific flags
follow those common flags. Both preserve the generated linker settings.
Set `alloc = true` to build `alloc` alongside `core` for BINSEC.

`features` enables features of the library under test. Use
`workspace-dependencies` for additional driver dependencies declared in
the library's `[workspace.dependencies]`.

```toml
default-features = false
features = ["hazmat"]
workspace-dependencies = ["crypto-bigint", "zeroize"]
```

To test an unoptimized caller while keeping the library optimized, put
that check in `ctverify/nlimbs.rs` and give it a separate build.

```toml
default-features = false

[build.release]

[build.nlimbs]
driver = "nlimbs.rs"
driver-opt-level = 0
```

`driver` names a Rust file beside `config.toml` (default `driver.rs`).
`driver-opt-level` overrides the generated driver package with a single
optimization level. `default-features` controls the library under test
and defaults to `true`. All three settings work with every backend.

## Wasmcop (experimental)

Run the same standalone driver with [Wasmcop](https://github.com/jedisct1/wasmcop)
on x86-64 Linux with AVX2, Valgrind, and glibc debug symbols. This backend was
[prototyped in our cargo-checkct fork](https://github.com/RustCrypto/cargo-checkct/pull/4).

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked --version '=0.1.0' --no-default-features wasmcop wasmcop-runner
cargo ctverify wasmcop
```

This samples four inputs per check under Wasmer Cranelift and Singlepass.
Use `-v` for raw output or `--color auto|always|never` as with `run`.
Checks return `()` and use `black_box`, so Wasmcop can warn that no secret
reached an output. Stock Valgrind skips variable-time instructions like division.

Without a standalone driver, Wasmcop builds the `driver` binary with
`--locked` using `checkct/driver/Cargo.toml` or `checkct/Cargo.toml`. Keep the
`rand_core` dependencies generated by `cargo checkct init`. Register
`cfg(ctverify_wasmcop)` in the driver's `unexpected_cfgs` lint settings and
select the Wasmcop hooks at the crate root. Only compile the original RNG,
entry point, and panic handler for native checks.

```rust,ignore
#[cfg(ctverify_wasmcop)]
extern crate ctverify_macros as checkct_macros;
#[cfg(ctverify_wasmcop)]
checkct_macros::wasmcop!();
```

## Callgrind (experimental)

With Valgrind installed, run `cargo ctverify callgrind` on the host. It
compares the execution count of each instruction in the driver executable
across four secret seeds, keeping public inputs fixed. This can miss changes
in instruction order, memory addresses, and code in shared libraries.

For an existing test binary, select the function to measure and supply two
or more distinct cases. Each run sets the named environment variable and
compares its instruction counts with the first case.

```sh
cargo ctverify callgrind --function my_crate::decode --cases TEST_KEY=0,1,2,15 \
  -- "$binary" --exact --ignored decoder
```

As a Cargo test runner, use the same command ending in `--` and let Cargo
append the executable and test arguments.

When building drivers, both sampling backends accept `--dir` and `--build`.
Each uses its own target, the selected profiles, and only the flags for that target.
Matching samples do not prove constant-time execution.

## GitHub Actions

The composite action defaults to BINSEC. Set `backend` to `wasmcop` or
`callgrind` to run a standalone driver with either sampling backend.

```yaml
jobs:
  ctverify:
    runs-on: ubuntu-latest
    permissions:
      contents: read
    steps:
      - uses: actions/checkout@v7
      - uses: RustCrypto/ctverify@master
        with:
          backend: callgrind
```

All backends accept `directory` (the library root) and `build`. Only BINSEC
uses `checks` (default `control-flow,memory-access,dividend,divisor`),
`timeout` (default 120 seconds per entry point), and `jobs` (parallel analyses).
Set `setup-only: true` to install the tools and run your own command.

The action caches BINSEC and the `cargo-checkct` build separately. Set
`require-binsec-cache: true` for jobs too short to build BINSEC on a miss. Both
sampling backends install Valgrind and share a cached `cargo-checkct`
binary. Wasmcop and its runner have their own cache.

## License

Licensed under either the [Apache License, Version 2.0] or the [MIT license]
at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

[crate-image]: https://img.shields.io/crates/v/ctverify?logo=rust
[crate-link]: https://crates.io/crates/ctverify
[docs-image]: https://docs.rs/ctverify/badge.svg
[docs-link]: https://docs.rs/ctverify/
[build-image]: https://github.com/RustCrypto/ctverify/actions/workflows/ctverify.yml/badge.svg?branch=master
[build-link]: https://github.com/RustCrypto/ctverify/actions/workflows/ctverify.yml?query=branch:master
[license-image]: https://img.shields.io/badge/license-Apache2.0/MIT-blue.svg
[rustc-image]: https://img.shields.io/badge/rustc-1.85+-blue.svg
[chat-image]: https://img.shields.io/badge/zulip-join_chat-blue.svg
[chat-link]: https://rustcrypto.zulipchat.com/#narrow/stream/260052-utils

[RustCrypto]: https://github.com/RustCrypto
[`cargo-checkct`]: https://github.com/RustCrypto/cargo-checkct
[BINSEC]: https://binsec.github.io/
[BINSEC and its dependencies]: https://github.com/RustCrypto/cargo-checkct#install
[Apache License, Version 2.0]: https://www.apache.org/licenses/LICENSE-2.0
[MIT license]: https://opensource.org/license/mit
