//! Wasmcop input hooks, adapted from RustCrypto/cargo-checkct#4.

#![no_std]
#![no_main]

mod driver;
checkct_macros::rng!();

#[link(wasm_import_module = "wasi_snapshot_preview1")]
unsafe extern "C" {
    fn random_get(buf: *mut u8, len: usize) -> u32;
}

#[link(wasm_import_module = "wasmcop")]
unsafe extern "C" {
    fn declassify_i32(value: u32) -> u32;
}

// Wasmcop marks the output of WASI random_get as secret.
#[unsafe(export_name = "__ctverify_private_rand_v1")]
pub extern "C" fn __checkct_private_rand() -> u8 {
    let mut byte = 0;
    // SAFETY: byte is writable for the duration of the one-byte request.
    if unsafe { random_get(&mut byte, 1) } != 0 {
        core::arch::wasm32::unreachable();
    }
    byte
}

pub fn __checkct_public_rand() -> u8 {
    let byte = __checkct_private_rand();
    // SAFETY: the Wasmcop hook accepts any i32 and returns the same bits.
    unsafe { declassify_i32(u32::from(byte)) as u8 }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
