//! Process-wide timing totals for the performance investigation (perf branch only).
//!
//! Every named step adds its elapsed time and a count to a shared table. A processor writes the
//! table to `$PERF_PROBE_FILE` when it runs out of work, then clears it.

use std::{
    collections::HashMap,
    future::Future,
    io::Write,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Default, Clone, Copy)]
struct Total {
    count: u64,
    nanos: u128,
    max_nanos: u128,
}

static TOTALS: Mutex<Option<HashMap<String, Total>>> = Mutex::new(None);

pub fn record(name: impl Into<String>, elapsed: Duration) {
    let nanos = elapsed.as_nanos();
    let mut guard = TOTALS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let total = guard
        .get_or_insert_with(HashMap::new)
        .entry(name.into())
        .or_default();
    total.count += 1;
    total.nanos += nanos;
    total.max_nanos = total.max_nanos.max(nanos);
}

pub struct Timer {
    name: Option<String>,
    started: Instant,
}

pub fn timer(name: impl Into<String>) -> Timer {
    Timer {
        name: Some(name.into()),
        started: Instant::now(),
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        if let Some(name) = self.name.take() {
            record(name, self.started.elapsed());
        }
    }
}

pub async fn timed<F: Future>(name: impl Into<String>, future: F) -> F::Output {
    let _timer = timer(name);
    future.await
}

pub fn has_data() -> bool {
    TOTALS
        .lock()
        .map(|guard| guard.as_ref().is_some_and(|totals| !totals.is_empty()))
        .unwrap_or(false)
}

/// Writes the table, largest total first, to `$PERF_PROBE_FILE` and clears it.
pub fn flush(heading: &str) {
    flush_samples();
    let totals = TOTALS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
        .unwrap_or_default();
    let Ok(path) = std::env::var("PERF_PROBE_FILE") else {
        return;
    };
    let mut rows: Vec<_> = totals.into_iter().collect();
    rows.sort_by(|a, b| b.1.nanos.cmp(&a.1.nanos));
    let mut text = format!("=== {heading}\nseconds\tcount\tavg_ms\tmax_ms\tname\n");
    for (name, total) in rows {
        let seconds = total.nanos as f64 / 1e9;
        let avg_ms = total.nanos as f64 / 1e6 / total.count.max(1) as f64;
        let max_ms = total.max_nanos as f64 / 1e6;
        text.push_str(&format!(
            "{seconds:.3}\t{}\t{avg_ms:.3}\t{max_ms:.3}\t{name}\n",
            total.count
        ));
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(text.as_bytes());
    }
}

static SAMPLES: Mutex<Option<std::io::BufWriter<std::fs::File>>> = Mutex::new(None);
static NOTE: Mutex<String> = Mutex::new(String::new());

/// Remembers a label for the unit of work in progress, such as the rule an entry resolved to.
/// Only meaningful while units run one at a time.
pub fn note(label: impl Into<String>) {
    if let Ok(mut note) = NOTE.lock() {
        *note = label.into();
    }
}

pub fn take_note() -> String {
    NOTE.lock().map(|mut note| std::mem::take(&mut *note)).unwrap_or_default()
}

/// Appends one unit of work to `$PERF_PROBE_FILE.samples` as
/// `unix_ms <tab> kind <tab> label <tab> micros`.
pub fn sample(kind: &str, label: &str, elapsed: Duration) {
    let Ok(path) = std::env::var("PERF_PROBE_FILE") else {
        return;
    };
    let mut guard = SAMPLES.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.is_none() {
        if let Ok(file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(format!("{path}.samples"))
        {
            *guard = Some(std::io::BufWriter::new(file));
        }
    }
    if let Some(writer) = guard.as_mut() {
        let unix_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|since| since.as_millis())
            .unwrap_or(0);
        let _ = writeln!(writer, "{unix_ms}\t{kind}\t{label}\t{}", elapsed.as_micros());
    }
}

pub fn flush_samples() {
    if let Ok(mut guard) = SAMPLES.lock() {
        if let Some(writer) = guard.as_mut() {
            let _ = std::io::Write::flush(writer);
        }
    }
}
