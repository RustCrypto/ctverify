//! Helpers for constant-time verification drivers.

#![no_std]
#![forbid(unsafe_code)]

/// Register integer checks using the driver's generated `checkct_macros` and `rng` modules.
///
/// Each `secret` or `public` argument draws fresh little-endian bytes from the
/// corresponding hook in `crate::rng`. Each zero-argument entry point passes
/// the result to [`core::hint::black_box`] to keep the computation live.
///
/// ```ignore
/// ctverify::check! {
///     pub fn choice_lt(secret a: u128, secret b: u128) -> u8 {
///         Choice::from_u128_lt(a, b).to_u8()
///     }
/// }
/// ```
#[macro_export]
#[allow(clippy::crate_in_macro_def, reason = "the driver provides the RNGs")]
macro_rules! check {
    ($(
        $(#[$attr:meta])*
        $vis:vis fn $name:ident(
            $($kind:ident $arg:ident: $ty:ty),+ $(,)?
        ) -> $result:ty $body:block
    )+) => {
        // BINSEC needs both symbols even for checks with only secret inputs.
        #[cfg(not(target_arch = "wasm32"))]
        const _: () = {
            #[used]
            static HOOKS: [fn() -> u8; 2] = [
                crate::rng::__checkct_private_rand,
                crate::rng::__checkct_public_rand,
            ];
        };

        $(
            $(#[$attr])*
            #[checkct_macros::checkct]
            $vis fn $name() {
                fn case($($arg: $ty),+) -> $result $body

                $(let $arg = <$ty>::from_le_bytes(
                    ::core::array::from_fn(|_| $crate::check!(@byte $kind))
                );)+
                ::core::hint::black_box(case($($arg),+));
            }
        )+
    };
    (@byte secret) => { crate::rng::__checkct_private_rand() };
    (@byte public) => { crate::rng::__checkct_public_rand() };
}
