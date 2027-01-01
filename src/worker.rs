//! Sender worker thread.
//!
//! One long-lived thread receives `SendJob`s from the UI, waits the (possibly
//! randomized) delay interruptibly, checks that the target window still has
//! focus and types the text. All results go back to the UI as `AppEvent`s.
//!
//! Compared to the Python version (a new thread per key press with
//! `time.sleep` and `root.after` from the worker) this gives us:
//! * no thread explosion / no races between concurrent sends;
//! * "Stop" and closing the window cancel a pending delay instantly;
//! * zero UI calls from background threads.

use std::thread::{self, JoinHandle};

use crossbeam_channel::Receiver;

use crate::core::engine::InputMethod;
use crate::events::{AbortReason, AppEvent, Emitter, SendJob, WorkerEvent, WorkerRequest};
use crate::platform::input;

pub fn spawn(rx: Receiver<WorkerRequest>, emitter: Emitter) -> std::io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("autosend-worker".to_owned())
        .spawn(move || worker_loop(rx, emitter))
}

fn worker_loop(rx: Receiver<WorkerRequest>, emitter: Emitter) {
    while let Ok(request) = rx.recv() {
        let WorkerRequest::Send(job) = request;
        let generation = job.generation;
        let event = match run_job(&job) {
            Ok(()) => WorkerEvent::Sent { generation },
            Err(reason) => WorkerEvent::Aborted { generation, reason },
        };
        emitter.emit(AppEvent::Worker(event));
    }
}

fn run_job(job: &SendJob) -> Result<(), AbortReason> {
    // Each job has its own cancel token: Stop/shutdown cancel the active job,
    // and releasing a held activation key cancels a pending repeat job without
    // affecting the user's quick tap of the key.
    let cancel = job.job_cancel.as_ref();
    let generation = job.job_generation;
    if cancel.is_cancelled(generation) {
        return Err(AbortReason::Cancelled);
    }
    // Interruptible delay: Stop / release / window close wake us immediately.
    if !cancel.wait(job.delay, generation) {
        return Err(AbortReason::Cancelled);
    }
    if cancel.is_cancelled(generation) {
        return Err(AbortReason::Cancelled);
    }
    // If the user switched to another window during the delay, do not type at all.
    if input::foreground_window() != job.target_window {
        return Err(AbortReason::FocusLost);
    }
    match job.input {
        InputMethod::Paste => input::instant_text(
            &job.text,
            job.target_window,
            job.press_enter,
            cancel,
            generation,
        ),
        InputMethod::Type => input::type_text(
            &job.text,
            job.target_window,
            job.press_enter,
            cancel,
            generation,
        ),
    }
}
