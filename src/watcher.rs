//! Background mode (`--watcher`): one quiet ring setting per power-source change.
//! Windows power broadcasts wake the worker; a periodic check also catches missed broadcasts.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::SetEvent;
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_CLOSE, WM_ENDSESSION, WM_POWERBROADCAST};

use crate::{
    cli,
    journal::Journal,
    power::PowerSource,
    win::{self, KernelObject, MessageWindow, MutexError},
};

/// Name of the mutex that lets only one watcher run.
pub const MUTEX_NAME: &str = r"Local\LecooRingChargeWatcher";
/// Name of the event that tells the watcher to exit.
pub const STOP_EVENT_NAME: &str = r"Local\LecooRingChargeWatcherStop";
/// The CLI's dim, slow (25 %) breathing preset, not the laptop sleep-mode setting.
pub const RESTING_EFFECT: &str = "sleep";
/// Debounce a bouncing plug before issuing a hardware command.
const SETTLE: Duration = Duration::from_millis(300);
const TICK: Duration = Duration::from_secs(1);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(4);
const RETRY_DELAY: Duration = Duration::from_secs(5);

/// The wake event of the worker thread, for the window procedure.
static WAKE: AtomicUsize = AtomicUsize::new(0);

fn note(journal: &Journal, message: &str) {
    if let Err(error) = journal.append(message) {
        eprintln!("journal: {error}");
    }
}

/// One command, no timed stages. `led sleep ...` would configure suspend, not current output.
fn ring_args(source: PowerSource) -> &'static [&'static str] {
    match source {
        PowerSource::Ac => &["led", "breath", RESTING_EFFECT],
        PowerSource::Battery => &["led", "custom", "0"],
    }
}

#[derive(Clone, Copy)]
enum ApplyFailure {
    TimedOut,
    Other,
}

impl ApplyFailure {
    fn retry_event(self, source: PowerSource) -> &'static str {
        match (self, source) {
            (Self::TimedOut, PowerSource::Ac) => r"Local\LecooRingRetryTimeoutAc",
            (Self::TimedOut, PowerSource::Battery) => r"Local\LecooRingRetryTimeoutBattery",
            (Self::Other, PowerSource::Ac) => r"Local\LecooRingRetryErrorAc",
            (Self::Other, PowerSource::Battery) => r"Local\LecooRingRetryErrorBattery",
        }
    }
}

/// The live watcher is retrying a failed command for this power source.
#[cfg(feature = "gui")]
pub fn pending_retry_text(source: PowerSource) -> Option<&'static str> {
    if win::named_event_is_signaled(ApplyFailure::TimedOut.retry_event(source)) {
        Some("Служба не ответила вовремя. Наблюдатель повторяет попытку.")
    } else if win::named_event_is_signaled(ApplyFailure::Other.retry_event(source)) {
        Some("Команда не выполнена. Наблюдатель повторяет попытку.")
    } else {
        None
    }
}

fn apply(source: PowerSource, journal: &Journal) -> Result<(), (ApplyFailure, String)> {
    let args = ring_args(source);
    let attempt = cli::run(args, COMMAND_TIMEOUT);
    if cli::failure_reason(&attempt).is_some() {
        let error = format!(
            "{}: {}",
            cli::display_args(args),
            cli::failure_text(&attempt)
        );
        note(journal, &format!("FAIL: {error}"));
        let kind = if matches!(attempt, Err(cli::RunError::TimedOut)) {
            ApplyFailure::TimedOut
        } else {
            ApplyFailure::Other
        };
        return Err((kind, error));
    }
    let message = match source {
        PowerSource::Ac => "AC: slow breathing (sleep)",
        PowerSource::Battery => "battery: ring off",
    };
    note(journal, message);
    Ok(())
}

/// Manually applies the same rule as the background watcher; unknown power never writes to the ring.
pub fn sync_ring() -> Result<PowerSource, String> {
    let source = PowerSource::now().ok_or_else(|| {
        "Не удалось определить источник питания. Настройки не изменены.".to_owned()
    })?;
    let journal = Journal::next_to_program().ok_or_else(|| "Журнал недоступен.".to_owned())?;
    apply(source, &journal).map_err(|(_, message)| message)?;
    Ok(source)
}

/// Tracks the most recent attempted source and a retry deadline after failure.
#[derive(Default)]
struct RingUpdate {
    attempted: Option<PowerSource>,
    retry_at: Option<Instant>,
}

impl RingUpdate {
    fn due(&self, source: Option<PowerSource>, now: Instant) -> Option<PowerSource> {
        source.filter(|source| {
            self.attempted != Some(*source) || self.retry_at.is_some_and(|retry| now >= retry)
        })
    }

    fn record(&mut self, source: PowerSource, succeeded: bool, finished: Instant) {
        self.attempted = Some(source);
        self.retry_at = (!succeeded).then_some(finished + RETRY_DELAY);
    }
}

fn milliseconds(duration: Duration) -> u32 {
    u32::try_from(duration.as_millis()).unwrap_or(u32::MAX)
}

fn watch(stop: &KernelObject, wake: &KernelObject, journal: &Journal, window: usize) {
    let mut update = RingUpdate::default();
    // Only the watcher owns these manual-reset events: they vanish when it stops.
    let retry_events = [PowerSource::Ac, PowerSource::Battery]
        .into_iter()
        .flat_map(|source| {
            [ApplyFailure::TimedOut, ApplyFailure::Other].map(|failure| failure.retry_event(source))
        })
        .filter_map(|name| win::create_event(name).map(|event| (name, event)))
        .collect::<Vec<_>>();
    for (_, event) in &retry_events {
        win::reset_event(event);
    }
    let attempt = |update: &mut RingUpdate, source| {
        let result = apply(source, journal);
        update.record(source, result.is_ok(), Instant::now());
        let pending = result.err().map(|(failure, _)| failure.retry_event(source));
        for (name, event) in &retry_events {
            if pending == Some(*name) {
                win::set_event(event);
            } else {
                win::reset_event(event);
            }
        }
    };
    if let Some(source) = PowerSource::now() {
        attempt(&mut update, source);
    }
    loop {
        match win::wait_any(&[stop, wake], milliseconds(TICK)) {
            Some(0) => break,
            Some(_) => {
                win::reset_event(wake);
            }
            None => {}
        }
        let Some(candidate) = update.due(PowerSource::now(), Instant::now()) else {
            continue;
        };
        if win::wait_any(&[stop], milliseconds(SETTLE)) == Some(0) {
            break;
        }
        if PowerSource::now() == Some(candidate) {
            attempt(&mut update, candidate);
        }
    }
    win::post_close_to(window);
}

/// Handles the messages of the hidden window: power broadcasts wake the worker,
/// the end of the session or a close request ends the program.
///
/// # Safety
///
/// Called by Windows with the arguments of the message being delivered.
unsafe extern "system" fn window_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_POWERBROADCAST => {
            let wake = WAKE.load(Ordering::Relaxed) as HANDLE;
            if !wake.is_null() {
                // SAFETY: `WAKE` holds the handle of a live event owned by `run` for as long as
                // the window exists.
                unsafe { SetEvent(wake) };
            }
        }
        WM_ENDSESSION | WM_CLOSE => win::quit_message_loop(),
        _ => {}
    }
    win::default_window_procedure(window, message, wparam, lparam)
}

/// Runs the watcher until it is asked to stop. Returns the exit code.
pub fn run() -> i32 {
    let Some(journal) = Journal::next_to_program() else {
        eprintln!("watcher: cannot find the program folder for the journal");
        return 1;
    };
    let mutex = match win::create_mutex(MUTEX_NAME) {
        Ok(mutex) => mutex,
        // Another watcher is already running; nothing left to do.
        Err(MutexError::AlreadyExists) => return 0,
        Err(MutexError::Failed(code)) => {
            note(&journal, &format!("cannot start: mutex error {code}"));
            return 1;
        }
    };
    let Some(stop) = win::create_event(STOP_EVENT_NAME) else {
        note(&journal, "cannot start: stop event error");
        return 1;
    };
    win::reset_event(&stop);
    let Some(wake) = win::create_event("") else {
        note(&journal, "cannot start: wake event error");
        return 1;
    };
    WAKE.store(wake.address(), Ordering::Relaxed);

    note(&journal, "watcher started");
    let window = match MessageWindow::new(
        "LecooPowerWatcherWindow",
        "LecooPowerWatcher",
        window_procedure,
    ) {
        Ok(window) => Some(window),
        Err(error) => {
            note(
                &journal,
                &format!(
                    "no power notifications ({error}), checking the power state once per second"
                ),
            );
            None
        }
    };

    thread::scope(|threads| {
        let worker = threads.spawn(|| {
            watch(
                &stop,
                &wake,
                &journal,
                window.as_ref().map_or(0, MessageWindow::id),
            )
        });
        if let Some(window) = &window {
            window.run_message_loop();
            win::set_event(&stop);
        }
        // Without a window there is no message loop; the worker is the only thing to wait for.
        if worker.join().is_err() {
            note(&journal, "worker thread panicked");
        }
    });

    WAKE.store(0, Ordering::Relaxed);
    drop(window);
    win::release_mutex(&mutex);
    note(&journal, "watcher stopped");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_command_retries_after_delay_until_success() {
        let mut update = RingUpdate::default();
        let now = Instant::now();
        let battery = Some(PowerSource::Battery);
        update.record(PowerSource::Battery, false, now);
        assert_eq!(update.due(battery, now), None);
        let retry = now + RETRY_DELAY;
        assert_eq!(update.due(None, retry), None);
        assert_eq!(update.due(battery, retry), battery);
        update.record(PowerSource::Battery, false, retry);
        assert_eq!(update.due(battery, retry), None);
        let next = retry + RETRY_DELAY;
        assert_eq!(update.due(battery, next), battery);
        update.record(PowerSource::Battery, true, next);
        assert_eq!(update.due(battery, next + RETRY_DELAY), None);
    }

    #[test]
    fn source_change_takes_precedence_over_a_pending_retry() {
        let mut update = RingUpdate::default();
        let now = Instant::now();
        update.record(PowerSource::Ac, true, now);
        update.record(PowerSource::Battery, false, now);
        assert_eq!(
            update.due(Some(PowerSource::Ac), now),
            Some(PowerSource::Ac)
        );
    }

    #[test]
    fn plugging_and_unplugging_each_send_one_quiet_command() {
        let mut update = RingUpdate::default();
        let now = Instant::now();
        let mut commands = Vec::new();
        for source in [
            None,
            Some(PowerSource::Battery),
            Some(PowerSource::Ac),
            None,
            Some(PowerSource::Ac),
            Some(PowerSource::Battery),
            Some(PowerSource::Battery),
        ] {
            if let Some(power) = update.due(source, now) {
                commands.push(ring_args(power).join(" "));
                update.record(power, true, now);
            }
        }
        assert_eq!(
            commands,
            ["led custom 0", "led breath sleep", "led custom 0"]
        );
    }

    #[test]
    fn starting_on_ac_applies_breath_once_and_ignores_duplicate_notifications() {
        let mut update = RingUpdate::default();
        let now = Instant::now();
        let mut commands = Vec::new();
        for source in [Some(PowerSource::Ac), Some(PowerSource::Ac), None] {
            if let Some(power) = update.due(source, now) {
                commands.push(ring_args(power).join(" "));
                update.record(power, true, now);
            }
        }
        assert_eq!(commands, ["led breath sleep"]);
    }
}
