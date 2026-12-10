//! What happened to recent requests that carried an `op_id`: whether they
//! finished, and whether any input reached the desktop. When a reply is
//! lost or times out, `outcome --op-id ID` tells the agent whether it is
//! safe to retry.

use serde::Serialize;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

const KEPT: usize = 256;

#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    pub op_id: String,
    pub command: String,
    /// `running`, `ok` or `failed`.
    pub state: &'static str,
    /// Whether input or a UI Automation action was sent to the desktop.
    pub input_sent: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub started_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_ms: Option<u64>,
}

struct Record {
    op_id: String,
    command: String,
    state: &'static str,
    input_sent: Arc<AtomicBool>,
    error: Option<String>,
    started_ms: u64,
    finished_ms: Option<u64>,
}

impl Record {
    fn snapshot(&self) -> Entry {
        Entry {
            op_id: self.op_id.clone(),
            command: self.command.clone(),
            state: self.state,
            input_sent: self.input_sent.load(Ordering::Relaxed),
            error: self.error.clone(),
            started_ms: self.started_ms,
            finished_ms: self.finished_ms,
        }
    }
}

/// Handle passed across worker threads so `sent()` is a single atomic store.
#[derive(Clone)]
pub struct Active {
    op_id: String,
    input_sent: Arc<AtomicBool>,
}

static ENTRIES: Mutex<VecDeque<Record>> = Mutex::new(VecDeque::new());

thread_local! {
    static CURRENT: RefCell<Option<Active>> = const { RefCell::new(None) };
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn lock_entries() -> std::sync::MutexGuard<'static, VecDeque<Record>> {
    ENTRIES.lock().unwrap_or_else(|e| e.into_inner())
}

/// RAII guard that records completion and clears the thread-local active
/// operation on drop (including early returns or panics).
pub struct Scope {
    finished: bool,
}

impl Scope {
    pub fn finish(mut self, error: Option<String>) {
        self.finished = true;
        end(error);
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        if !self.finished {
            end(Some("operation aborted".into()));
        }
    }
}

/// Starts journaling `op` for `command` on this thread and returns a guard
/// that guarantees `end()` runs even on unwind.
pub fn begin(op: &str, command: &str) -> Scope {
    let input_sent = Arc::new(AtomicBool::new(false));
    let mut entries = lock_entries();
    if entries.len() >= KEPT {
        entries.pop_front();
    }
    entries.push_back(Record {
        op_id: op.to_string(),
        command: command.to_string(),
        state: "running",
        input_sent: input_sent.clone(),
        error: None,
        started_ms: now_ms(),
        finished_ms: None,
    });
    drop(entries);
    enter(Some(Active {
        op_id: op.to_string(),
        input_sent,
    }));
    Scope { finished: false }
}

/// Finishes this thread's operation.
fn end(error: Option<String>) {
    let active = CURRENT.with(|c| c.borrow_mut().take());
    if let Some(active) = active {
        let mut entries = lock_entries();
        if let Some(e) = entries.iter_mut().rev().find(|e| e.op_id == active.op_id) {
            e.state = if error.is_some() { "failed" } else { "ok" };
            e.error = error;
            e.finished_ms = Some(now_ms());
        }
    }
}

/// The operation this thread works for.
pub fn current() -> Option<Active> {
    CURRENT.with(|c| c.borrow().clone())
}

/// Makes this (worker) thread work for `op`.
pub fn enter(op: Option<Active>) {
    CURRENT.with(|c| *c.borrow_mut() = op);
}

/// Notes that this thread's operation is about to send input.
pub fn sent() {
    CURRENT.with(|c| {
        if let Some(active) = c.borrow().as_ref() {
            active.input_sent.store(true, Ordering::Relaxed);
        }
    });
}

pub fn lookup(op: &str) -> Option<Entry> {
    lock_entries()
        .iter()
        .rev()
        .find(|e| e.op_id == op)
        .map(Record::snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operations_record_input_and_outcome() {
        let scope = begin("test-op-1", "click");
        assert_eq!(lookup("test-op-1").unwrap().state, "running");
        sent();
        scope.finish(None);
        let e = lookup("test-op-1").unwrap();
        assert!(e.input_sent);
        assert_eq!(e.state, "ok");
        assert!(current().is_none());
        assert!(lookup("never-sent").is_none());

        // Dropping a scope without finish marks the operation failed and clears TLS.
        {
            let _aborted = begin("test-op-2", "click");
            assert_eq!(lookup("test-op-2").unwrap().state, "running");
        }
        assert_eq!(lookup("test-op-2").unwrap().state, "failed");
        assert!(current().is_none());
    }
}
