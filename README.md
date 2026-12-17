# [RustCrypto]: ctverify

[![Build Status][build-image]][build-link]
![Apache2/MIT licensed][license-image]
![Rust Version][rustc-image]

`cargo ctverify` checks compiled Rust code for secret-dependent branches and
memory accesses. This prototype forwards commands to [`cargo-checkct`], which
builds your verification drivers and runs [BINSEC] on the resulting binaries.
Wasmcop support is planned.

## Usage

Follow the [upstream installation instructions] for BINSEC and `cargo-checkct`,
then install `ctverify` with Cargo.

```sh
cargo install --locked --git https://github.com/RustCrypto/ctverify
```

From the root of a library with a `checkct/` workspace, run

```sh
cargo ctverify run
```

For a new library, run `cargo ctverify init` first and add your checks to
`checkct/driver/src/driver.rs`. See [`cargo-checkct`] for driver examples.

## License

Licensed under either the [Apache License, Version 2.0] or the [MIT license]
at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

[build-image]: https://github.com/RustCrypto/ctverify/actions/workflows/ctverify.yml/badge.svg?branch=master
[build-link]: https://github.com/RustCrypto/ctverify/actions/workflows/ctverify.yml?query=branch:master
[license-image]: https://img.shields.io/badge/license-Apache2.0/MIT-blue.svg
[rustc-image]: https://img.shields.io/badge/rustc-1.85+-blue.svg

[RustCrypto]: https://github.com/RustCrypto
[`cargo-checkct`]: https://github.com/Ledger-Donjon/cargo-checkct
[BINSEC]: https://binsec.github.io/
[upstream installation instructions]: https://github.com/Ledger-Donjon/cargo-checkct#install
[Apache License, Version 2.0]: https://www.apache.org/licenses/LICENSE-2.0
[MIT license]: https://opensource.org/license/mit
