# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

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
