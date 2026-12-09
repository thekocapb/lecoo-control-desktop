//! Control of the background watcher and of its logon task in the Windows scheduler.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::{
    cli,
    watcher::{MUTEX_NAME, STOP_EVENT_NAME},
    win,
};

/// The scheduler task that starts the watcher when the user logs on.
pub const TASK_NAME: &str = "LecooRingChargeWatcher";

const POWERSHELL_TIMEOUT: Duration = Duration::from_secs(25);
const START_TIMEOUT: Duration = Duration::from_millis(1500);
const STOP_TIMEOUT: Duration = Duration::from_secs(3);
const POLL: Duration = Duration::from_millis(100);

/// What the scheduler knows about the logon task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    /// The task exists and starts at the next logon.
    Ready,
    /// The task exists and its action is running right now.
    Running,
    /// The task exists but Windows does not start it.
    Disabled,
    /// There is no such task.
    Missing,
}

impl TaskState {
    /// As shown in the window.
    pub fn text(self) -> &'static str {
        match self {
            Self::Ready => "включён",
            Self::Running => "задача выполняется",
            Self::Disabled => "задача отключена",
            Self::Missing => "не настроен",
        }
    }
}

/// Reads the logon task's state from the scheduler.
pub fn task_state() -> TaskState {
    let script =
        format!("(Get-ScheduledTask -TaskName '{TASK_NAME}' -ErrorAction SilentlyContinue).State");
    match powershell(&script).as_deref() {
        Ok("Ready") => TaskState::Ready,
        Ok("Running") => TaskState::Running,
        Ok("Disabled") => TaskState::Disabled,
        _ => TaskState::Missing,
    }
}

/// Makes (or replaces) the logon task so that the watcher starts with Windows.
/// `program` is the watcher's own exe; it is what the task will start.
pub fn install(program: &Path) -> Result<(), String> {
    expect_ok(&powershell(&install_script(&program.to_string_lossy())))
}

/// Removes the logon task.
pub fn remove() -> Result<(), String> {
    expect_ok(&powershell(&remove_script()))
}

fn expect_ok(answer: &Result<String, String>) -> Result<(), String> {
    match answer.as_deref() {
        Ok("OK") => Ok(()),
        Ok(other) => Err(format!("планировщик ответил: {other}")),
        Err(reason) => Err(reason.to_owned()),
    }
}

/// A text inside single quotes in PowerShell; a quote inside it is written twice.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn install_script(program: &str) -> String {
    format!(
        "$a = New-ScheduledTaskAction -Execute {} -Argument '--watcher'; \
         $t = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME; \
         $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries \
             -StartWhenAvailable -ExecutionTimeLimit ([TimeSpan]::Zero); \
         Register-ScheduledTask -TaskName {} -Action $a -Trigger $t -Settings $s \
             -Description {} -Force | Out-Null; \
         'OK'",
        quoted(program),
        quoted(TASK_NAME),
        quoted("Lecoo: slow LED ring breathing on AC, off on battery")
    )
}

fn remove_script() -> String {
    format!(
        "if (Get-ScheduledTask -TaskName {} -ErrorAction SilentlyContinue) {{ \
             Unregister-ScheduledTask -TaskName {} -Confirm:$false }}; \
         'OK'",
        quoted(TASK_NAME),
        quoted(TASK_NAME)
    )
}

/// True while a watcher process runs.
pub fn watcher_running() -> bool {
    win::mutex_exists(MUTEX_NAME)
}

/// Starts the watcher from `program` (this exe) unless it already runs.
pub fn watcher_start(program: &Path) -> Result<(), String> {
    if watcher_running() {
        return Ok(());
    }
    Command::new(program)
        .arg("--watcher")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(win::HIDDEN_PROCESS)
        .spawn()
        .map_err(|error| format!("не удалось запустить: {error}"))?;
    wait_until(watcher_running, START_TIMEOUT)
        .ok_or_else(|| "не запустился (подробности в watcher.log)".to_owned())
}

/// Tells the running watcher to exit and waits for it.
pub fn watcher_stop() -> Result<(), String> {
    // No event means no watcher is running: nothing to stop.
    let Some(event) = win::open_event(STOP_EVENT_NAME) else {
        return Ok(());
    };
    if !win::set_event(&event) {
        return Err("не удалось передать сигнал остановки".to_owned());
    }
    wait_until(|| !watcher_running(), STOP_TIMEOUT).ok_or_else(|| "не остановился".to_owned())
}

/// Waits until `condition` holds; `None` when it still does not after `timeout`.
fn wait_until(condition: impl Fn() -> bool, timeout: Duration) -> Option<()> {
    let deadline = Instant::now() + timeout;
    while !condition() {
        if Instant::now() >= deadline {
            return None;
        }
        thread::sleep(POLL);
    }
    Some(())
}

/// Runs a PowerShell snippet hidden and returns what it printed.
/// A failure comes back as text that explains it.
fn powershell(script: &str) -> Result<String, String> {
    let program = windows_powershell()?;
    let wrapped = format!(
        "[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false); \
         $ErrorActionPreference = 'Stop'; {script}"
    );
    let encoded = encode_command(&wrapped);
    let attempt = cli::run_program(
        &program,
        &["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded],
        POWERSHELL_TIMEOUT,
    );
    let output = attempt.map_err(|error| format!("планировщик: {error}"))?;
    let answer = output.stdout.trim();
    if !output.success() || answer.is_empty() {
        let detail = cli::first_error_line(&output);
        return Err(if detail.is_empty() {
            "планировщик не ответил".to_owned()
        } else {
            detail
        });
    }
    Ok(answer.to_owned())
}

/// The full path of Windows PowerShell, which every Windows has.
fn windows_powershell() -> Result<String, String> {
    let root = std::env::var_os("SystemRoot")
        .ok_or_else(|| "не найдена системная папка Windows".to_owned())?;
    Ok(PathBuf::from(root)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
        .to_string_lossy()
        .into_owned())
}

/// `-EncodedCommand` takes the script as UTF-16 little-endian bytes written in Base64.
fn encode_command(script: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let triple = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let value = u32::from(triple[0]) << 16 | u32::from(triple[1]) << 8 | u32::from(triple[2]);
        encoded.push(char::from(ALPHABET[value as usize >> 18 & 63]));
        encoded.push(char::from(ALPHABET[value as usize >> 12 & 63]));
        encoded.push(if chunk.len() > 1 {
            char::from(ALPHABET[value as usize >> 6 & 63])
        } else {
            '='
        });
        encoded.push(if chunk.len() > 2 {
            char::from(ALPHABET[value as usize & 63])
        } else {
            '='
        });
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encoded_command_matches_powershell_format() {
        // The well-known encoding of `dir`.
        assert_eq!(encode_command("dir"), "ZABpAHIA");
        // One leftover byte gives one padding sign; two chars are four bytes, so none.
        assert_eq!(encode_command("a"), "YQA=");
        assert_eq!(encode_command("ab"), "YQBiAA==");
        // A Cyrillic letter is two bytes in UTF-16: U+0436 -> 36 04.
        assert_eq!(encode_command("ж"), "NgQ=");
    }

    #[test]
    fn install_script_starts_the_program_and_names_the_task() {
        let program = r"C:\Apps\it's\LecooControl.exe";
        let script = install_script(program);
        assert!(
            script.contains("-Execute 'C:\\Apps\\it''s\\LecooControl.exe' -Argument '--watcher'"),
            "{script}"
        );
        assert!(
            script.contains("-TaskName 'LecooRingChargeWatcher' -Action $a -Trigger $t"),
            "{script}"
        );
        assert!(script.contains("-AtLogOn -User $env:USERNAME"), "{script}");
        assert!(
            script.contains("-ExecutionTimeLimit ([TimeSpan]::Zero)"),
            "{script}"
        );
        assert!(script.ends_with("'OK'"));
        assert_eq!(quoted("a'b"), "'a''b'");
    }

    #[test]
    fn remove_script_only_removes_an_existing_task() {
        let script = remove_script();
        assert!(script.starts_with("if (Get-ScheduledTask -TaskName 'LecooRingChargeWatcher' -ErrorAction SilentlyContinue) {"), "{script}");
        assert!(
            script.contains(
                "Unregister-ScheduledTask -TaskName 'LecooRingChargeWatcher' -Confirm:$false"
            ),
            "{script}"
        );
        assert!(script.ends_with("'OK'"));
    }

    #[test]
    fn scheduler_answers_are_classified() {
        assert_eq!(TaskState::Ready.text(), "включён");
        assert_eq!(TaskState::Missing.text(), "не настроен");
        assert_eq!(expect_ok(&Ok("OK".to_owned())), Ok(()));
        assert_eq!(
            expect_ok(&Ok("отказано".to_owned())),
            Err("планировщик ответил: отказано".to_owned())
        );
        assert_eq!(
            expect_ok(&Err("таймаут".to_owned())),
            Err("таймаут".to_owned())
        );
    }

    #[test]
    fn waiting_gives_up_after_the_timeout() {
        let started = Instant::now();
        assert_eq!(wait_until(|| false, Duration::from_millis(250)), None);
        assert!(started.elapsed() >= Duration::from_millis(250));
        assert_eq!(wait_until(|| true, Duration::from_secs(1)), Some(()));
    }
}
