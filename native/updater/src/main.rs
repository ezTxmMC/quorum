//! Standalone update window for Quorum.
//!
//! Quorum cannot show progress while it is being replaced, and a running AppImage unmounts its own files on exit.
//! So the app copies this binary out, starts it and quits; the window stays up until the new version is in place.

mod install;
mod launch;
mod window;

use std::env;
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::thread;

use install::{Job, Phase};

fn main() -> ExitCode {
    let job = match Job::parse(env::args_os().skip(1)) {
        Ok(job) => Arc::new(job),
        Err(error) => {
            eprintln!("quorum-updater: {error}");
            return ExitCode::from(2);
        }
    };
    let phase = Arc::new(Mutex::new(Phase::WaitingForExit));
    let worker = thread::spawn({
        let job = Arc::clone(&job);
        let phase = Arc::clone(&phase);
        move || {
            install::run(&job, |next| {
                // Start the updated app immediately once the swap is done instead of waiting for GUI teardown.
                if next == Phase::Done {
                    restart(&job);
                }
                let mut guard = phase
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *guard = next;
            })
        }
    });
    // Without a display the update still has to happen, so a window that fails to open is not an error.
    let _ = window::show(Arc::clone(&phase), job.language);
    let outcome = worker
        .join()
        .unwrap_or(Phase::Failed("worker crashed".into()));
    if outcome == Phase::Cancelled {
        return ExitCode::SUCCESS;
    }
    if outcome == Phase::Done {
        return ExitCode::SUCCESS;
    }
    // After a failed swap the target is still the old version: starting it beats leaving the user without an app.
    restart(&job);
    ExitCode::FAILURE
}

fn restart(job: &Job) {
    if !launch::start(&job.target, &job.relaunch) {
        eprintln!("quorum-updater: could not start {}", job.target.display());
    }
}
