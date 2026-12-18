//! Run one check per process, keeping setup outside the measured region.

mod driver;
checkct_macros::rng!();

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static PRIVATE: AtomicU64 = AtomicU64::new(0);
static PUBLIC: AtomicU64 = AtomicU64::new(0x0123_4567_89ab_cdef);

// Emit the low byte before advancing so the first draw is the seed's low
// byte. In particular, a zero seed produces an all-zero input.
fn draw(state: &AtomicU64) -> u8 {
    let mut x = state.load(Relaxed);
    let byte = x as u8;

    // Use Marsaglia's xor64 transition (Xorshift RNGs, section 3, p. 4)
    // to vary subsequent bytes without branching on the seed.
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    state.store(x, Relaxed);
    byte
}

pub fn __checkct_private_rand() -> u8 {
    draw(&PRIVATE)
}

pub fn __checkct_public_rand() -> u8 {
    draw(&PUBLIC)
}

fn sample(check: fn()) {
    let seed = std::env::var("CTVERIFY_SEED").unwrap().parse().unwrap();
    PRIVATE.store(seed, Relaxed);
    __ctverify_measure(check);
}

// Callgrind toggles collection on entry and return. Keep the symbol and
// prevent the call from becoming a tail jump.
#[unsafe(no_mangle)]
#[inline(never)]
pub fn __ctverify_measure(check: fn()) {
    std::hint::black_box(check)();
    std::hint::black_box(());
}
