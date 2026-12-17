use cmov::Cmov;

ctverify::check! {
    pub fn cmovnz(secret a: u32, secret b: u32, secret cond: u8) -> u32 {
        let mut out = a;
        out.cmovnz(&b, cond);
        out
    }
}
