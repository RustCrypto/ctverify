# RustCrypto: ctverify

`cargo ctverify` is a constant-time verification wrapper which forwards its
arguments to [`cargo-checkct`] and lets us wrap up repetitive boilerplate across
projects.

Aspirationally it also lets us abstract over `cargo checkct` and `wasmcop`, but
that isn't implemented yet.

[`cargo-checkct`]: https://github.com/Ledger-Donjon/cargo-checkct
