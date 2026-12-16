// SPDX-License-Identifier: GPL-3.0-or-later

//! Background reader for local AI coding-tool logs.
//!
//! The thread only exists while the AI Usage feature is enabled: disabling it stops the
//! thread and frees every parsed record. Log parsing is incremental and runs off the
//! daemon's async loop so a large first scan never stalls telemetry or D-Bus.

use kairo_core::ai_usage::{
    AiUsageSummary, ClaudeCodeScanner, PlanLimitsReader, default_claude_roots,
    default_plan_limits_path,
};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tracing::info;

#[derive(Default)]
struct Signal {
    wake: Mutex<bool>,
    cv: Condvar,
}

impl Signal {
    fn notify(&self) {
        if let Ok(mut w) = self.wake.lock() {
            *w = true;
            self.cv.notify_one();
        }
    }

    fn wait(&self, timeout: Duration) {
        let Ok(guard) = self.wake.lock() else {
            return;
        };
        if let Ok((mut g, _)) = self.cv.wait_timeout_while(guard, timeout, |w| !*w) {
            *g = false;
        }
    }
}

struct Running {
    stop: Arc<AtomicBool>,
    signal: Arc<Signal>,
}

/// Re-read interval in milliseconds, shared with the thread (set from the config).
type Interval = Arc<AtomicU64>;

/// When the summary was computed, and the summary itself.
type Latest = Arc<Mutex<Option<(Instant, Arc<AiUsageSummary>)>>>;

#[derive(Default)]
pub struct AiUsageWorker {
    latest: Latest,
    running: Option<Running>,
    interval_ms: Interval,
}

impl AiUsageWorker {
    /// Starts or stops the reader and applies the configured re-read interval.
    pub fn configure(&mut self, enabled: bool, interval: Duration) {
        let ms = interval.as_millis().max(1) as u64;
        let old = self.interval_ms.swap(ms, Ordering::Relaxed);
        if old != ms
            && old != 0
            && let Some(r) = &self.running
        {
            // Wake the thread so a shorter interval takes effect now.
            r.signal.notify();
        }
        self.set_enabled(enabled);
    }

    fn set_enabled(&mut self, enabled: bool) {
        match (enabled, self.running.is_some()) {
            (true, false) => self.start(),
            (false, true) => {
                if let Some(r) = self.running.take() {
                    r.stop.store(true, Ordering::Relaxed);
                    r.signal.notify();
                }
                if let Ok(mut l) = self.latest.lock() {
                    *l = None;
                }
                info!("AI usage tracking stopped");
            }
            _ => {}
        }
    }

    fn start(&mut self) {
        let stop = Arc::new(AtomicBool::new(false));
        let signal = Arc::new(Signal::default());
        let (t_stop, t_signal, t_latest) = (stop.clone(), signal.clone(), self.latest.clone());
        let t_interval = self.interval_ms.clone();
        let spawned = std::thread::Builder::new()
            .name("kairo-ai-usage".into())
            .stack_size(1024 * 1024)
            .spawn(move || {
                let mut scanner = ClaudeCodeScanner::new(default_claude_roots());
                let mut limits = PlanLimitsReader::new(default_plan_limits_path());
                while !t_stop.load(Ordering::Relaxed) {
                    let now_ms = chrono::Utc::now().timestamp_millis();
                    scanner.refresh(now_ms);
                    let mut summary = scanner.summary(now_ms);
                    summary.plan_limits = limits.read(now_ms);
                    let summary = Arc::new(summary);
                    if t_stop.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(mut l) = t_latest.lock() {
                        *l = Some((Instant::now(), summary));
                    }
                    let ms = t_interval.load(Ordering::Relaxed).max(1);
                    t_signal.wait(Duration::from_millis(ms));
                }
            });
        if spawned.is_ok() {
            info!("AI usage tracking started");
            self.running = Some(Running { stop, signal });
        }
    }

    /// Latest computed summary (None while disabled or before the first scan finishes).
    pub fn latest(&self) -> Option<Arc<AiUsageSummary>> {
        self.latest
            .lock()
            .ok()
            .and_then(|l| l.as_ref().map(|(_, s)| s.clone()))
    }

    /// Returns the latest summary and, if it is older than the configured interval
    /// (say the thread is mid-wait after the interval was shortened), asks for a fresh
    /// scan. The result is picked up by the next request; the caller never blocks.
    pub fn latest_and_refresh(&self) -> Option<Arc<AiUsageSummary>> {
        let (age, summary) = match self.latest.lock().ok().and_then(|l| l.clone()) {
            Some((at, s)) => (Some(at.elapsed()), Some(s)),
            None => (None, None),
        };
        let interval = Duration::from_millis(self.interval_ms.load(Ordering::Relaxed).max(1));
        if age.is_none_or(|a| a >= interval)
            && let Some(r) = &self.running
        {
            r.signal.notify();
        }
        summary
    }
}
