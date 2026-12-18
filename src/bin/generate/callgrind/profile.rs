//! Read uncompressed, instruction-only Callgrind profiles.

use std::{collections::BTreeMap, fs, io, path::Path};

/// Compare the returned maps by address so equal totals cannot hide a change
/// in which instructions ran. Use the same executable for every sample.
pub(super) fn profile(path: &Path, binary: &Path) -> io::Result<BTreeMap<u64, u64>> {
    counts(&fs::read_to_string(path)?, binary)
}

fn counts(text: &str, binary: &Path) -> io::Result<BTreeMap<u64, u64>> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "invalid Callgrind profile");
    let (header, body) = text.split_once("\nsummary: ").ok_or_else(invalid)?;
    if !header.lines().any(|s| s == "positions: instr")
        || !header.lines().any(|s| s == "events: Ir")
    {
        return Err(invalid());
    }
    let mut lines = body.lines();
    let summary = lines
        .next()
        .ok_or_else(invalid)?
        .trim()
        .parse::<u64>()
        .map_err(|_| invalid())?;
    let mut own = false;
    let mut inclusive = false;
    let mut total = 0u64;
    let mut result = BTreeMap::new();

    for line in lines.by_ref() {
        if let Some(cost) = line.strip_prefix("0x") {
            let (pc, n) = cost.split_once(' ').ok_or_else(invalid)?;
            let pc = u64::from_str_radix(pc, 16).map_err(|_| invalid())?;
            let n = n.trim().parse::<u64>().map_err(|_| invalid())?;

            // A calls= record adds an inclusive cost at the caller's PC.
            // Callee instructions already have their own exclusive records.
            if !inclusive {
                total = total.checked_add(n).ok_or_else(invalid)?;
                if own && n != 0 {
                    *result.entry(pc).or_default() += n;
                }
            }
            inclusive = false;
        } else if inclusive {
            return Err(invalid());
        } else if let Some(object) = line.strip_prefix("ob=") {
            own = Path::new(object) == binary;
        } else if line.starts_with("calls=") {
            inclusive = true;
        } else if let Some(value) = line.strip_prefix("totals: ") {
            // Validate all objects to catch truncated files before comparing
            // just the instructions in the driver executable.
            if total != summary
                || value.trim().parse::<u64>() != Ok(total)
                || lines.any(|s| !s.trim().is_empty())
            {
                return Err(invalid());
            }
            if result.is_empty() {
                return Err(io::Error::other(
                    "Callgrind collected no driver instructions",
                ));
            }
            return Ok(result);
        } else if !line.is_empty() && !line.contains('=') && !line.starts_with('#') {
            return Err(invalid());
        }
    }
    Err(invalid())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(body: &str) -> io::Result<BTreeMap<u64, u64>> {
        let text = format!("positions: instr\nevents: Ir\nsummary: 6\n{body}\ntotals: 6");
        counts(&text, Path::new("/test"))
    }

    #[test]
    fn compare_exclusive_instruction_counts() {
        let a = parse("ob=/test\n0x10 1\ncalls=1 0x20\n0x10 3\n0x10 2\nob=/lib\n0x20 3").unwrap();
        assert_eq!(a, BTreeMap::from([(0x10, 3)]));
        let b = parse("ob=/test\n0x11 3\nob=/lib\n0x20 3").unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn require_a_complete_profile_with_driver_costs() {
        for body in [
            "",
            "ob=/lib\n0x10 6",
            "ob=/test\n0x10 5",
            "ob=/test\n0x10 6\n0x11 bad",
            "ob=/test\n0x10 6\ncalls=1 0x20",
            "ob=/test\n0x10 6\ntotals: 6\n0x20 1",
        ] {
            assert!(parse(body).is_err(), "{body}");
        }
    }
}
