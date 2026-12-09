//! Talking to the Lecoo Control Center client, `lecoo-ctrl.exe`.

use std::io::{self, Read};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::win;

/// The client that ships with Lecoo Control Center.
pub const CLIENT: &str = r"C:\Program Files\LecooControlCenter\lecoo-ctrl.exe";

/// How long a program may keep its output pipes open after it exited.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(3);
const POLL_INTERVAL: Duration = Duration::from_millis(15);
/// Lines of the client's usage text; they are not the reason a command failed.
const USAGE_STARTS: [&str; 4] = ["Использование", "Для получения", "Опции", "Аргументы"];

/// What a finished program printed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// `None` when the process was terminated without an exit code.
    pub exit_code: Option<i32>,
    /// Decoded as UTF-8, which is what the client prints whatever the console code page is.
    pub stdout: String,
    pub stderr: String,
}

impl Output {
    /// True when the program exited with code 0.
    pub fn success(&self) -> bool {
        self.exit_code == Some(0)
    }
}

/// Why a program run has no usable output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunError {
    /// The program could not be started.
    Spawn(String),
    /// It did not exit in time (or kept its pipes open) and was terminated.
    TimedOut,
    /// The program could not be waited for or its output could not be read.
    Read(String),
}

impl RunError {
    /// Short reason for the status line.
    pub fn describe(&self) -> &str {
        match self {
            Self::Spawn(message) | Self::Read(message) => message,
            Self::TimedOut => "служба не ответила вовремя",
        }
    }
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.describe())
    }
}

/// One program run: what it printed, or why there is nothing.
pub type Attempt = Result<Output, RunError>;

/// Runs the Lecoo Control Center client and waits up to `timeout` for it to exit.
pub fn run(args: &[&str], timeout: Duration) -> Attempt {
    run_program(CLIENT, args, timeout)
}

/// Runs any program hidden (no console window) and waits up to `timeout` for it to exit.
pub fn run_program(program: &str, args: &[&str], timeout: Duration) -> Attempt {
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(win::HIDDEN_PROCESS)
        .spawn()
    {
        Ok(child) => child,
        Err(error) => return Err(RunError::Spawn(io_reason(&error))),
    };
    let stdout = child.stdout.take().map(read_in_background);
    let stderr = child.stderr.take().map(read_in_background);

    let deadline = Instant::now() + timeout;
    let exit_code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL_INTERVAL),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(RunError::Read(io_reason(&error)));
            }
        }
    };
    let stdout = drain(stdout)?;
    let stderr = drain(stderr)?;
    match exit_code {
        Some(_) => Ok(Output {
            exit_code,
            stdout,
            stderr,
        }),
        None => Err(RunError::TimedOut),
    }
}

/// The client's own first line of error text, without its usage help.
pub fn first_error_line(output: &Output) -> String {
    [&output.stderr, &output.stdout]
        .iter()
        .flat_map(|text| text.lines())
        .map(str::trim)
        .find(|line| !line.is_empty() && !USAGE_STARTS.iter().any(|start| line.starts_with(start)))
        .unwrap_or_default()
        .to_owned()
}

/// Why an attempt is not a success.
pub fn failure_reason(attempt: &Attempt) -> Option<String> {
    match attempt {
        Ok(output) => (output.exit_code != Some(0)).then(|| match output.exit_code {
            Some(code) => format!("код {code}"),
            None => "процесс убит".to_owned(),
        }),
        Err(error) => Some(error.describe().to_owned()),
    }
}

/// Text for the status line when a command did not succeed.
pub fn failure_text(attempt: &Attempt) -> String {
    let Some(reason) = failure_reason(attempt) else {
        return String::from("Команда выполнена.");
    };
    let line = attempt.as_ref().map_or(String::new(), first_error_line);
    if line.is_empty() {
        format!("Не выполнено ({reason})")
    } else {
        format!("Не выполнено ({reason}): {line}")
    }
}

/// The command line as shown to the user: arguments with spaces are quoted.
pub fn display_args(args: &[&str]) -> String {
    args.iter()
        .map(|argument| {
            if argument.is_empty() || argument.contains([' ', '\t', '"']) {
                format!("\"{}\"", argument.replace('"', "\\\""))
            } else {
                (*argument).to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Starts the long-running "monitoring" stream. Its standard input stays open (it is kept inside
/// the returned child), so the client does not see the end of it.
pub fn start_monitoring(rate: Duration) -> io::Result<Child> {
    Command::new(CLIENT)
        .args(["monitoring", "--rate", &rate.as_secs().to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(win::HIDDEN_PROCESS)
        .spawn()
}

/// Reads a stream to its end on another thread and hands the text over as UTF-8.
fn read_in_background(mut reader: impl Read + Send + 'static) -> mpsc::Receiver<String> {
    let (send, done) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = reader.read_to_end(&mut bytes);
        let _ = send.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    done
}

/// Waits for a reader thread to finish and takes its text.
fn drain(reader: Option<mpsc::Receiver<String>>) -> Result<String, RunError> {
    match reader {
        None => Err(RunError::Read("нет канала вывода".to_owned())),
        Some(done) => match done.recv_timeout(DRAIN_TIMEOUT) {
            Ok(text) => Ok(text),
            Err(_) => Err(RunError::TimedOut),
        },
    }
}

/// The message of an I/O error, with the Windows error code when there is one.
fn io_reason(error: &io::Error) -> String {
    match error.raw_os_error() {
        Some(code) => format!("ошибка Windows {code}: {error}"),
        None => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn display_args_quotes_only_what_needs_it() {
        assert_eq!(display_args(&["power"]), "power");
        assert_eq!(
            display_args(&["led", "flash", "alert", "--for", "2"]),
            "led flash alert --for 2"
        );
        assert_eq!(
            display_args(&["charge", "--min", "55", "--max", "60"]),
            "charge --min 55 --max 60"
        );
        assert_eq!(display_args(&["a b", "", "c"]), "\"a b\" \"\" c");
    }

    #[test]
    fn first_error_line_skips_usage_and_empty_lines() {
        let output = Output {
            exit_code: Some(2),
            stdout: String::new(),
            stderr: "Использование: lecoo-ctrl <команда>\n\n  Неизвестная команда\n".to_owned(),
        };
        assert_eq!(first_error_line(&output), "Неизвестная команда");
        assert_eq!(
            first_error_line(&Output {
                stderr: String::new(),
                ..output
            }),
            ""
        );
    }

    #[test]
    fn failure_reason_and_text() {
        let ok = Ok(Output {
            exit_code: Some(0),
            stdout: String::new(),
            stderr: String::new(),
        });
        assert_eq!(failure_reason(&ok), None);

        let refused = Ok(Output {
            exit_code: Some(3),
            stdout: String::new(),
            stderr: "Служба недоступна\n".to_owned(),
        });
        assert_eq!(failure_reason(&refused).as_deref(), Some("код 3"));
        assert_eq!(
            failure_text(&refused),
            "Не выполнено (код 3): Служба недоступна"
        );

        let timed_out: Attempt = Err(RunError::TimedOut);
        assert_eq!(
            failure_text(&timed_out),
            "Не выполнено (служба не ответила вовремя)"
        );
    }

    #[test]
    fn runs_a_program_and_reports_a_missing_one() {
        let system_root = std::env::var_os("SystemRoot").expect("Windows sets SystemRoot");
        let program = Path::new(&system_root)
            .join("System32")
            .join("cmd.exe")
            .to_string_lossy()
            .into_owned();
        let attempt = run_program(&program, &["/c", "echo hello"], Duration::from_secs(10));
        let output = attempt.expect("cmd.exe runs");
        assert_eq!(output.stdout.trim(), "hello");

        let missing = run_program(r"C:\no\such\program-4711.exe", &[], Duration::from_secs(5));
        assert!(matches!(missing, Err(RunError::Spawn(_))));
    }
}
