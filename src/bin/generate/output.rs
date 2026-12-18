//! Render verification results and retain full diagnostics for failures.

use anstream::{AutoStream, ColorChoice};
use anstyle::{AnsiColor, Style};
use std::{
    env,
    ffi::OsString,
    io::{self, BufRead, BufReader, Write},
    process::{Command, ExitStatus, Stdio},
};

const GREEN: Style = AnsiColor::Green.on_default().bold();
const RED: Style = AnsiColor::Red.on_default().bold();
const YELLOW: Style = AnsiColor::Yellow.on_default().bold();

pub(super) struct Output {
    verbose: bool,
    color: ColorChoice,
    diagnostics: Vec<(Option<String>, Vec<u8>)>,
}

impl Output {
    pub fn parse(args: &mut Vec<OsString>) -> io::Result<Self> {
        let color =
            super::take_option(args, "--color")?.or_else(|| env::var("CARGO_TERM_COLOR").ok());
        let color = match color.as_deref().unwrap_or("auto") {
            "auto" => ColorChoice::Auto,
            "always" => ColorChoice::Always,
            "never" => ColorChoice::Never,
            _ => return Err(io::Error::other("expected --color auto, always, or never")),
        };
        let len = args.len();
        args.retain(|arg| arg != "-v" && arg != "--verbose");
        Ok(Self {
            verbose: args.len() != len,
            color,
            diagnostics: Vec::new(),
        })
    }

    pub fn prepare(&self, cmd: &mut Command, label: Option<&str>) -> io::Result<()> {
        if let Some(label) = label {
            let mut err = AutoStream::new(io::stderr(), self.color);
            if self.verbose {
                writeln!(err, "ctverify: {label}")?;
            } else {
                writeln!(err, "{GREEN}   Verifying{GREEN:#} {label}")?;
            }
        }
        cmd.env(
            "CARGO_TERM_COLOR",
            match self.color {
                ColorChoice::Always => "always",
                ColorChoice::Never => "never",
                _ => "auto",
            },
        );
        Ok(())
    }

    pub fn run(&mut self, cmd: &mut Command, label: Option<&str>) -> io::Result<ExitStatus> {
        self.prepare(cmd, label)?;
        if self.verbose {
            return cmd.status();
        }

        // Cargo diagnostics stay live on stderr. cargo-checkct includes both
        // BINSEC streams in each job's stdout block, even for unknown results.
        let mut child = cmd.stdout(Stdio::piped()).spawn()?;
        let mut out = AutoStream::new(io::stdout(), self.color);
        let mut log = Vec::new();
        let reader = BufReader::new(child.stdout.take().unwrap());
        let result = render(reader, &mut out, &mut log);
        let status = child.wait()?;
        if let Some(counts) = result? {
            let (word, style) = match (counts.failed, counts.unknown, status.success()) {
                (0, 0, true) => ("ok", GREEN),
                (0, 1.., _) => ("unknown", YELLOW),
                _ => ("FAILED", RED),
            };
            writeln!(
                out,
                "\ntest result: {style}{word}{style:#}. {} passed; {} failed; {} unknown\n",
                counts.passed, counts.failed, counts.unknown
            )?;
            if status.success() && counts.failed == 0 && counts.unknown == 0 {
                return Ok(status);
            }
        }
        if !log.is_empty() {
            self.diagnostics.push((label.map(str::to_owned), log));
        }
        Ok(status)
    }

    pub fn wasmcop(
        &mut self,
        cmd: &mut Command,
        backend: &str,
        calls: &[&str],
    ) -> io::Result<ExitStatus> {
        if self.verbose {
            return cmd.status();
        }
        // Wasmcop emits one report when the compiler finishes. Leave stderr live.
        let report = cmd.stderr(Stdio::inherit()).output()?;
        let mut out = AutoStream::new(io::stdout(), self.color);
        if !report.status.success() {
            writeln!(out, "test result: {RED}FAILED{RED:#} ({backend})")?;
        } else if let Some((warning, notes)) = clean_report(&report.stdout, backend, calls) {
            for call in calls {
                let probe = call
                    .trim_end_matches("()")
                    .trim_start_matches("__ctverify_probe_");
                // Different modules can export the same name.
                let (id, name) = probe.split_once('_').unwrap_or(("?", probe));
                writeln!(
                    out,
                    "test {name} [#{id}] [{backend}] ... {GREEN}ok{GREEN:#}"
                )?;
            }
            if !warning.is_empty() {
                writeln!(
                    out,
                    "{YELLOW}{warning}{YELLOW:#} (all {} checks)",
                    calls.len()
                )?;
            }
            write!(out, "{notes}")?;
            writeln!(
                out,
                "\ntest result: {GREEN}ok{GREEN:#}. {} passed; 0 failed\n",
                calls.len()
            )?;
            return Ok(report.status);
        }
        self.diagnostics
            .push((Some(format!("Wasmcop {backend}")), report.stdout));
        Ok(report.status)
    }

    /// Keep diagnostics visible even if a later profile passes.
    pub fn finish(self) -> io::Result<()> {
        let mut out = io::stdout().lock();
        for (label, log) in self.diagnostics {
            if let Some(label) = label {
                writeln!(out, "\n--- {label} ---")?;
            }
            out.write_all(&log)?;
        }
        Ok(())
    }
}

/// Only condense complete, clean reports. Fold an identical warning across
/// all probes, preserving the list of unchecked instructions and other notes.
fn clean_report<'a>(log: &'a [u8], backend: &str, calls: &[&str]) -> Option<(&'a str, &'a str)> {
    let mut text = std::str::from_utf8(log).ok()?;
    let prefix = format!("  {backend}: warning: ");
    let mut common = None;
    for call in calls {
        let (block, rest) = text.split_once("\n\n")?;
        text = rest;
        let (name, details) = block.split_once('\n')?;
        if name != call.strip_suffix("()")? {
            return None;
        }
        let (result, warning) = details.split_once('\n').unwrap_or((details, ""));
        if result != "  no findings" || warning.contains('\n') {
            return None;
        }
        if !warning.is_empty() && !warning.starts_with(&prefix) {
            return None;
        }
        if common
            .replace(warning)
            .is_some_and(|prior| prior != warning)
        {
            return None;
        }
    }
    if !text.is_empty() && !text.starts_with("Not checked, ") && !text.starts_with("Note: ") {
        return None;
    }
    Some((common?, text))
}

#[derive(Default)]
struct Counts {
    passed: usize,
    failed: usize,
    unknown: usize,
}

/// Parallel workers emit uninterrupted blocks in completion order. Only
/// suppress the log if every block and the final verdict were recognized.
fn render(
    mut input: impl BufRead,
    mut out: impl Write,
    log: &mut Vec<u8>,
) -> io::Result<Option<Counts>> {
    let mut counts = Counts::default();
    let mut pending = None;
    let mut summary = false;
    let mut verdict = None;
    loop {
        let start = log.len();
        if input.read_until(b'\n', log)? == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&log[start..]);
        let line = line.trim_end_matches(['\r', '\n']);
        if summary {
            if !line.is_empty() && !line.starts_with(' ') {
                verdict = Some(line.to_owned());
                break;
            }
        } else if let Some(status) = line.strip_prefix("  => ") {
            let Some(name) = pending.take() else { break };
            let (count, word, style) = match status {
                "secure" => (&mut counts.passed, "ok", GREEN),
                "insecure" | "error" => (&mut counts.failed, "FAILED", RED),
                "unknown" => (&mut counts.unknown, "unknown", YELLOW),
                _ => break,
            };
            *count += 1;
            writeln!(out, "test {name} ... {style}{word}{style:#}")?;
        } else if pending.is_some() {
            if !line.starts_with("  ") {
                break;
            }
        } else if let Some(header) = line.strip_prefix("Driver ") {
            let Some(name) = check_name(header) else {
                break;
            };
            pending = Some(name);
        } else if line == "Summary:" {
            summary = true;
        } else if start == 0 {
            // Keep the backend's preamble, including warnings, visible.
            out.write_all(log)?;
            log.clear();
        } else if !line.is_empty() {
            break;
        }
    }
    let expected = if counts.failed > 0 {
        matches!(verdict.as_deref(), Some("ERROR" | "INSECURE"))
    } else if counts.unknown > 0 {
        verdict.as_deref() == Some("UNKNOWN")
    } else {
        counts.passed > 0 && verdict.as_deref() == Some("SECURE")
    };
    let extra = input.read_to_end(log)?;
    Ok((expected && extra == 0).then_some(counts))
}

fn check_name(header: &str) -> Option<String> {
    let (driver, rest) = header.split_once(", target ")?;
    let (target, name) = rest.strip_suffix(':')?.split_once(", entrypoint ")?;
    if driver.is_empty() || target.is_empty() || name.is_empty() {
        return None;
    }
    Some(if driver == "driver" {
        let name = name.strip_prefix("driver::driver::").unwrap_or(name);
        format!("{name} [{target}]")
    } else {
        format!("{driver}::{name} [{target}]")
    })
}

#[cfg(test)]
mod tests {
    use super::clean_report;

    #[test]
    fn condense_only_complete_wasmcop_reports() {
        let calls = ["a()", "b()"];
        let clean = "a\n  no findings\n\nb\n  no findings\n\n";
        let parse = |text: &str| clean_report(text.as_bytes(), "cranelift", &calls).is_some();
        assert!(parse(clean));
        let warning = "  cranelift: warning: no output";
        let notes =
            "Not checked, since this Valgrind can't see them:\n  div\n\nNote: partial coverage\n";
        let report = clean.replace("\n\n", &format!("\n{warning}\n\n")) + notes;
        assert_eq!(
            clean_report(report.as_bytes(), "cranelift", &calls),
            Some((warning, notes))
        );
        assert!(!parse(&report.replacen(
            warning,
            "  cranelift: skipped: unavailable",
            1
        )));
        assert!(!parse(&report.replacen("no output", "different", 1)));
        assert!(!parse(&clean.replace("no findings", "FAILED")));
        assert!(!parse(&clean.replace("b\n", "a\n")));
        assert!(!parse(clean.trim_end()));
        assert!(!parse(&(clean.to_owned() + "unexpected\n")));
    }
}
