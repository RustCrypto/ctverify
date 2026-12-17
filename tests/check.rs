//! Exercise input generation without a verifier.

mod checkct_macros {
    // Register the generated entry points with the Rust test harness.
    pub use core::prelude::v1::test as checkct;
}

mod rng {
    use core::sync::atomic::{AtomicU8, Ordering};

    pub fn __checkct_private_rand() -> u8 {
        static NEXT: AtomicU8 = AtomicU8::new(1);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    pub fn __checkct_public_rand() -> u8 {
        0xaa
    }
}

ctverify::check! {
    fn mixed_inputs(secret x: u32, public y: u16, secret z: u8) -> u32 {
        assert_eq!(x, 0x0403_0201);
        assert_eq!(y, 0xaaaa);
        assert_eq!(z, 5);
        x ^ u32::from(y)
    }

    fn signed_input(public x: i8) -> i8 {
        assert_eq!(x, -86);
        x
    }
}
