//! The stopwatch in the wall: `MACH9_TRACE=<file>` logs how long things take.

use std::io::Write;
use std::sync::OnceLock;
use std::time::Instant;

static FILE: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();

/// Times `work` under a name, when anyone is watching.
pub fn time<T>(name: &str, work: impl FnOnce() -> T) -> T {
    let Some(path) = FILE.get_or_init(|| std::env::var_os("MACH9_TRACE").map(Into::into)) else {
        return work();
    };
    let start = Instant::now();
    let out = work();
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(
            file,
            "{name}\t{:.1}",
            start.elapsed().as_secs_f64() * 1000.0
        );
    }
    out
}
