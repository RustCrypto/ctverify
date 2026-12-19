# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## 0.2.1 (2026-12-18)
### Added
- Automatic lookup of BINSEC in the active opam switch when it is missing
  from `PATH` ([#19])
- Bare `cargo ctverify` runs backends in the order listed under `default`
  in `ctverify/config.toml` ([#22])

### Changed
- Compact, colored output for BINSEC and Wasmcop by default, with `-v` for
  raw output and `--color auto|always|never` for color selection ([#20], [#21])
- Clearer errors for missing drivers and Wasmcop setup failures ([#22])

[#19]: https://github.com/RustCrypto/ctverify/pull/19
[#20]: https://github.com/RustCrypto/ctverify/pull/20
[#21]: https://github.com/RustCrypto/ctverify/pull/21
[#22]: https://github.com/RustCrypto/ctverify/pull/22

## 0.2.0 (2026-12-18)
### Added
- Experimental `cargo ctverify wasmcop` and `cargo ctverify callgrind` commands
  for standalone drivers ([#13], [#14])
- `backend` input for the composite GitHub Action, defaulting to `binsec` ([#15])
- Top-level `--help` and `--version` without requiring `cargo-checkct` ([#16])
- Per-build `driver`, `driver-opt-level`, and `default-features` settings for
  standalone drivers ([#17])

[#13]: https://github.com/RustCrypto/ctverify/pull/13
[#14]: https://github.com/RustCrypto/ctverify/pull/14
[#15]: https://github.com/RustCrypto/ctverify/pull/15
[#16]: https://github.com/RustCrypto/ctverify/pull/16
[#17]: https://github.com/RustCrypto/ctverify/pull/17

## 0.1.1 (2026-12-17)
### Added
- `overflow-checks = "both"` as shorthand for `overflow-checks = [false, true]`

## 0.1.0 (2026-12-17)
### Added
- Composite GitHub Action for running `ctverify` with BINSEC ([#4])
- `ctverify::check!` macro for declaring secret and public inputs ([#5])
- Automatic workspace generation for standalone `ctverify/driver.rs` files
  ([#6], [#7])
- Named builds in `ctverify/config.toml` with configurable targets,
  optimization levels, overflow checks, and per-target `rustflags` ([#8])

[#4]: https://github.com/RustCrypto/ctverify/pull/4
[#5]: https://github.com/RustCrypto/ctverify/pull/5
[#6]: https://github.com/RustCrypto/ctverify/pull/6
[#7]: https://github.com/RustCrypto/ctverify/pull/7
[#8]: https://github.com/RustCrypto/ctverify/pull/8

## 0.0.1 (2026-12-16)

Initial release
