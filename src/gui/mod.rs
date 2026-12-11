//! The window (`LecooControl.exe` without arguments).
//!
//! Seven pages over the same client commands the menu uses. Everything that talks to the client
//! runs on other threads; the window thread only draws and handles the answers that come back.

#[cfg(test)]
mod tests;

mod history;
mod pages;
pub(crate) mod theme;
mod tray;

use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Child;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use egui::{Layout, RichText, Ui};

use crate::{
    cli,
    journal::Journal,
    logic,
    power::{self, PowerSource},
    snapshot,
    state::DeviceState,
    tasks, watcher, win,
};

/// How long the client may take for a command that changes a setting.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(6);
/// The slower readings are taken this often while the window is open.
const REFRESH_EVERY: Duration = Duration::from_secs(15);
/// How many journal lines the ring page shows.
const JOURNAL_LINES: usize = 40;

/// The pages of the window, in the order of the buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Status,
    Power,
    Charge,
    Fans,
    Lights,
    Ring,
    Service,
    History,
}

/// The names of the pages, as the buttons on the left spell them.
pub const PAGE_NAMES: [&str; 8] = [
    "Статус",
    "Питание",
    "Зарядка",
    "Вентиляторы",
    "Подсветка",
    "Кольцо и зарядка",
    "Служба",
    "Графики",
];

const PAGES: [(&str, Page); 8] = [
    (PAGE_NAMES[0], Page::Status),
    (PAGE_NAMES[1], Page::Power),
    (PAGE_NAMES[2], Page::Charge),
    (PAGE_NAMES[3], Page::Fans),
    (PAGE_NAMES[4], Page::Lights),
    (PAGE_NAMES[5], Page::Ring),
    (PAGE_NAMES[6], Page::Service),
    (PAGE_NAMES[7], Page::History),
];

/// The tone of the status line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Good,
    Bad,
    Neutral,
}

impl Tone {
    fn color(self) -> egui::Color32 {
        match self {
            Self::Good => theme::GOOD,
            Self::Bad => theme::BAD,
            Self::Neutral => theme::MUTED,
        }
    }
}

/// A line of the status bar.
struct Footer {
    text: String,
    tone: Tone,
}

/// The bookkeeping of the hidden self-test (`--smoke`).
struct Smoke {
    report: std::path::PathBuf,
    started: Instant,
    /// How long the window is made to draw before it reports and closes.
    runs_for: Duration,
    /// How often the window's state was brought up to date.
    ticks: u32,
    /// How often the window was drawn.
    frames: u32,
    /// Presses of mouse buttons and keys that reached the window while it was tested.
    inputs: u32,
    backend: String,
    /// Memory and processor time once the window is up and running.
    after_start: Option<win::ProcessLoad>,
}

impl Smoke {
    /// How long the hidden window runs by default.
    const DEFAULT_RUN: Duration = Duration::from_secs(4);
    /// Frames that are drawn before the cost of a frame is measured.
    const SETTLED_FRAMES: u32 = 10;
}

/// Opens the window without showing it, lets it run for a few seconds and writes down what it
/// did. This checks that the window opens, draws and reads the laptop for real, without a
/// single pixel appearing on the user's screen. Returns the exit code.
pub fn smoke(report: &Path) -> i32 {
    smoke_of(false, report)
}

/// Opens the window the way the user gets it, but far outside every screen: it is a real,
/// visible window (it gets frames and events, and reads the laptop by itself) that nobody can
/// see or click. This is the check for "the window opens and fills with data by itself", which
/// the hidden `--smoke` cannot prove. Returns the exit code.
pub fn smoke_offscreen(report: &Path) -> i32 {
    smoke_of(true, report)
}

fn smoke_of(offscreen: bool, report: &Path) -> i32 {
    let options = eframe::NativeOptions {
        viewport: if offscreen {
            // 30000 points is outside every monitor: the window is real but lands nowhere.
            egui::ViewportBuilder::default()
                .with_title("Lecoo Control Center")
                .with_inner_size(theme::WINDOW_SIZE)
                .with_icon(theme::icon())
                .with_position(egui::pos2(-30000.0, -30000.0))
                .with_decorations(false)
                .with_taskbar(false)
                .with_active(false)
                .with_mouse_passthrough(true)
        } else {
            egui::ViewportBuilder::default()
                .with_title("Lecoo Control Center")
                .with_inner_size(theme::WINDOW_SIZE)
                .with_icon(theme::icon())
                .with_visible(false)
        },
        centered: false,
        ..Default::default()
    };
    // A longer run shows whether the memory grows: set LECOO_SMOKE_SECONDS for that.
    let runs_for = std::env::var("LECOO_SMOKE_SECONDS")
        .ok()
        .and_then(|seconds| seconds.parse::<u64>().ok())
        .filter(|seconds| *seconds > 0)
        .map_or(Smoke::DEFAULT_RUN, Duration::from_secs);
    let report_file = report.to_path_buf();
    let started = Instant::now();
    // A watchdog, in case the window system never hands over a frame.
    let watchdog_report = report_file.clone();
    thread::spawn(move || {
        thread::sleep(runs_for + Duration::from_secs(12));
        // By now nobody is waiting for this file except the person who started the test.
        let _ = std::fs::write(
            watchdog_report,
            format!(
                "TIMEOUT: the window never closed after {:?}\n",
                started.elapsed()
            ),
        );
        std::process::exit(2);
    });
    match eframe::run_native(
        "Lecoo Control Center",
        options,
        Box::new(move |cc| {
            Ok(Box::new(
                App::new(cc.egui_ctx.clone()).smoking(&report_file, runs_for),
            ))
        }),
    ) {
        Ok(()) => 0,
        Err(error) => {
            let _ = std::fs::write(
                report,
                format!("FAILED: the window could not be opened: {error}\n"),
            );
            1
        }
    }
}

impl Footer {
    fn new(text: impl Into<String>, tone: Tone) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

/// A change the user asked for: client arguments and what to say about it.
#[derive(Debug, Clone, PartialEq)]
struct Command {
    args: Vec<String>,
    /// Shown in the status line when the command succeeded.
    ok_text: String,
    /// Whether the slower readings are taken again after the command.
    refresh_after: bool,
    /// The question the user answers with "Да" before the command runs.
    confirm: Option<String>,
    /// A tray command must surface errors even when the main window is minimized.
    from_tray: bool,
}

impl Command {
    fn new(ok_text: impl Into<String>, args: &[&str]) -> Self {
        Self {
            args: args.iter().map(|argument| (*argument).to_owned()).collect(),
            ok_text: ok_text.into(),
            refresh_after: true,
            confirm: None,
            from_tray: false,
        }
    }

    fn confirm(mut self, question: impl Into<String>) -> Self {
        self.confirm = Some(question.into());
        self
    }

    fn without_refresh(mut self) -> Self {
        self.refresh_after = false;
        self
    }

    fn argument_list(&self) -> Vec<&str> {
        self.args.iter().map(String::as_str).collect()
    }
}

/// Something the user asked for that may have to be confirmed first.
enum Action {
    Command(Command),
    /// The client's own `hwtest`, which opens a console window and asks questions there.
    HardwareTest,
}

impl Action {
    /// The question to ask before starting, if any.
    fn question(&self) -> Option<String> {
        match self {
            Self::Command(command) => command.confirm.clone(),
            Self::HardwareTest => Some(
                "Проверка железа по очереди меняет подсветку, вентиляторы и кольцо и спрашивает о результате \
                 в отдельном окне. После неё настройки могут остаться изменёнными.\n\nОткрыть окно проверки?"
                    .to_owned(),
            ),
        }
    }

    fn start(self, app: &mut App) {
        match self {
            Self::Command(command) => app.start(command),
            Self::HardwareTest => app.hardware_test(),
        }
    }
}

/// What the window does when the user asks for something. A window that only *records* (for the
/// tests) notes these instead of doing them.
#[derive(Debug, Clone, PartialEq)]
enum Recorded {
    Command(Command),
    Read(Vec<String>),
    HardwareTest,
    WatcherStarted,
    WatcherStopped,
    TaskInstalled,
    TaskRemoved,
    RingSync,
}

/// Which fan a fixed speed is meant for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FanTarget {
    Cpu,
    Gpu,
    Both,
}

impl FanTarget {
    fn word(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Gpu => "gpu",
            Self::Both => "both",
        }
    }

    fn caption(self) -> &'static str {
        match self {
            Self::Cpu => "ЦП",
            Self::Gpu => "ГП",
            Self::Both => "оба",
        }
    }
}

/// What a worker thread reports back to the window.
enum Msg {
    /// One line of the live stream.
    Live(String, Instant),
    /// The live stream ended (the daemon may have been restarted).
    StreamEnded,
    State(Box<DeviceState>),
    Command {
        command: Command,
        result: cli::Attempt,
    },
    /// Text for the output box of the "Служба" page, and what to say about it.
    Output {
        text: String,
        footer: Footer,
    },
    WatcherStarted(Result<(), String>),
    WatcherStopped(Result<(), String>),
    TaskInstalled(Result<(), String>),
    TaskRemoved(Result<(), String>),
    TaskState(tasks::TaskState),
    Journal(String),
    RingSync(Result<PowerSource, String>),
}

/// Opens the window and returns when the user closes it.
pub fn run() -> i32 {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Lecoo Control Center")
            .with_inner_size(theme::WINDOW_SIZE)
            .with_min_inner_size(theme::WINDOW_SIZE)
            .with_icon(theme::icon()),
        centered: true,
        ..Default::default()
    };
    match eframe::run_native(
        "Lecoo Control Center",
        options,
        Box::new(|cc| {
            let mut app = App::new(cc.egui_ctx.clone());
            match tray::Tray::start(cc.egui_ctx.clone()) {
                Ok(tray) => app.tray = Some(tray),
                Err(error) => eprintln!("трей недоступен: {error}"),
            }
            Ok(Box::new(app))
        }),
    ) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("окно: {error}");
            1
        }
    }
}

/// Everything the window shows and remembers between frames.
pub struct App {
    ctx: egui::Context,
    sender: Sender<Msg>,
    receiver: Receiver<Msg>,
    tray: Option<tray::Tray>,
    /// The daemon's live stream; kept here because it holds the input pipe the client needs.
    stream: Option<Child>,
    /// Set only by [`Self::smoking`]: makes the window close itself and report what it did.
    smoke: Option<Smoke>,
    /// How many lines of the live stream arrived.
    live_lines: u32,
    state: DeviceState,
    history: history::History,
    history_span_seconds: u64,
    page: Page,
    footer: Footer,
    /// What waits for the user's "Да".
    pending: Option<Action>,
    /// True while a command or a manual ring sync runs.
    busy: bool,
    refreshing: bool,
    /// True once the first readings were asked for.
    begun: bool,
    /// True once the first readings arrived.
    ready: bool,
    /// True while the window is minimized; the slower readings pause then.
    minimized: bool,
    last_refresh: Option<Instant>,
    watcher_running: bool,
    task_state: Option<tasks::TaskState>,
    /// True when the window talks to the client; a window made by [`Self::for_show`] never does.
    live: bool,
    /// True once the user typed a charge limit of their own; the fields then stop following
    /// the active limits.
    charge_edited: bool,
    journal_loading: bool,
    /// Set only in a window that records instead of doing (see [`Recorded`]).
    recorded: Option<Vec<Recorded>>,

    // What the user types into the pages.
    charge_min: i32,
    charge_max: i32,
    fan_target: FanTarget,
    fan_speed: i32,
    keyboard_level: i32,
    ring_level: i32,
    show_sleep_lighting: bool,
    sleep_level: i32,
    sleep_breath: &'static str,
    breath: &'static str,
    flash: &'static str,
    flash_seconds: i32,
    alarm_threshold: i32,
    service_output: String,
    journal: String,
}

impl App {
    /// An empty window that reads the laptop when it is first drawn.
    fn new(ctx: egui::Context) -> Self {
        theme::install(&ctx);
        let mut app = Self::empty(ctx, DeviceState::default());
        app.live = true;
        app
    }

    /// A window that shows the given state and never talks to the client (for `--shots`).
    pub fn for_show(ctx: egui::Context, state: DeviceState) -> Self {
        theme::install(&ctx);
        let mut app = Self::empty(ctx, state);
        app.footer = Footer::new("Готово.", Tone::Good);
        app.ready = true;
        app.watcher_running = true;
        app.task_state = Some(tasks::TaskState::Ready);
        app.service_output =
            "Контроллер: IT5571 (Рев. 07)\nСмещение HRAM: 0x0400\nВерсия службы: 0.6.0".to_owned();
        app.journal = "12:00:00 watcher started\n12:00:01 AC: slow breathing (sleep)\n12:40:00 battery: ring off\n".to_owned();
        app
    }

    /// A window for the tests: shows the given state and *records* what the user asks for
    /// instead of doing it, so buttons can be pressed without touching the laptop.
    #[cfg(test)]
    fn recording(state: DeviceState) -> Self {
        let mut app = Self::for_show(egui::Context::default(), state);
        app.recorded = Some(Vec::new());
        app.begun = true; // the readings of a recording window are never started
        app
    }

    /// True when the window has set its readings going; for the tests.
    #[cfg(test)]
    fn readings_started(&self) -> bool {
        self.begun
    }

    /// What the state pass of one frame does; for the tests.
    #[cfg(test)]
    fn start_of_frame(&mut self, ctx: &egui::Context) {
        self.pump();
        self.start_readings();
        let _ = ctx;
    }

    /// True once the state has been asked for; for the tests.
    #[cfg(test)]
    fn state_is_coming(&self) -> bool {
        self.refreshing || self.state.reachable
    }

    /// What a recording window was asked to do so far.
    #[cfg(test)]
    fn recorded(&self) -> &[Recorded] {
        self.recorded.as_deref().unwrap_or(&[])
    }

    /// The number of the open page; for the tests.
    #[cfg(test)]
    fn showing(&self) -> usize {
        PAGES
            .iter()
            .position(|(_, page)| *page == self.page)
            .unwrap_or(0)
    }

    /// Generate clearly labeled synthetic points for the screenshot renderer only.
    pub(crate) fn seed_history_preview(&mut self) {
        let now = Instant::now();
        for step in (0..=90).rev() {
            let mut state = self.state.clone();
            state.cpu_temp = Some(49 + (step % 19) / 3);
            state.system_temp = Some(34 + (step % 15) / 5);
            state.cpu_rpm = Some(2400 + (step % 19) * 35);
            state.gpu_rpm = Some(2600 + (step % 13) * 30);
            self.history
                .push(now - Duration::from_secs(step as u64), &state);
        }
    }

    /// Selects the sleep lighting tab for `--shots` without sending a command.
    pub(crate) fn show_sleep_lighting_preview(&mut self) {
        self.show_sleep_lighting = true;
    }

    /// Opens the confirmation dialog with a typical question, so `--shots` can draw it.
    pub fn ask_for_show(&mut self) {
        self.pending = Some(Action::Command(
            Command::new("Вентилятор ЦП: турбо.", &["fan", "cpu", "turbo"]).confirm(
                "Турбо — максимальные обороты без ограничений, режим помечен разработчиками \
                 контроллера как небезопасный. Включить?",
            ),
        ));
    }

    fn empty(ctx: egui::Context, state: DeviceState) -> Self {
        let (sender, receiver) = mpsc::channel();
        let (charge_min, charge_max) = (
            state.charge_min.unwrap_or(80),
            state.charge_max.unwrap_or(90),
        );
        Self {
            ctx,
            sender,
            receiver,
            tray: None,
            stream: None,
            smoke: None,
            live_lines: 0,
            state,
            history: history::History::default(),
            history_span_seconds: 900,
            page: Page::Status,
            footer: Footer::new("Запуск…", Tone::Good),
            pending: None,
            busy: false,
            refreshing: false,
            begun: false,
            ready: false,
            minimized: false,
            last_refresh: None,
            watcher_running: false,
            task_state: None,
            live: false,
            charge_edited: false,
            journal_loading: false,
            recorded: None,
            charge_min,
            charge_max,
            fan_target: FanTarget::Cpu,
            fan_speed: 150,
            keyboard_level: 100,
            ring_level: 64,
            show_sleep_lighting: false,
            sleep_level: 0,
            sleep_breath: "sleep",
            breath: "sleep",
            flash: "alert",
            flash_seconds: 2,
            alarm_threshold: 95,
            service_output: String::new(),
            journal: String::new(),
        }
    }

    /// Opens the page with this number; the numbers follow [`PAGE_NAMES`].
    pub fn show_page(&mut self, index: usize) {
        self.open(PAGES[index.min(PAGES.len() - 1)].1);
    }

    /// Makes the window close itself after a few seconds and write down whether it opened,
    /// drew and read the laptop. Used by `--smoke`, which never shows the window.
    ///
    /// The window still reads the laptop, but a button press in it only records what it would
    /// have done: a window nobody looks at must not change any setting.
    fn smoking(mut self, report: &Path, runs_for: Duration) -> Self {
        // Not recording: the point is to prove that a window nobody touches reads the laptop.
        // A button pressed in it would only be written down, never carried out.
        self.recorded = Some(Vec::new());
        self.smoke = Some(Smoke {
            report: report.to_path_buf(),
            started: Instant::now(),
            runs_for,
            ticks: 0,
            frames: 0,
            inputs: 0,
            backend: String::new(),
            after_start: None,
        });
        self
    }

    fn open(&mut self, page: Page) {
        self.page = page;
        if page == Page::Ring && self.live {
            self.load_journal();
            self.read_task_state();
        }
    }

    // ----- background work -----

    /// Runs `work` on another thread and hands its result to the window.
    fn spawn(&self, work: impl FnOnce() -> Msg + Send + 'static) {
        // A window that only records never starts a thread; but the hidden test window reads
        // through the same path, so it is allowed to read.
        let blocked = match self.smoke.is_some() {
            true => false,
            false => self.recorded.is_some(),
        };
        if blocked {
            return;
        }
        let sender = self.sender.clone();
        let ctx = self.ctx.clone();
        // A thread that cannot be started simply never answers; the status line then keeps
        // its "выполняется" text, which is the truth of the matter.
        let _ = thread::spawn(move || {
            let message = work();
            // The receiver lives exactly as long as the window.
            let _ = sender.send(message);
            ctx.request_repaint();
        });
    }

    /// Starts the readings and the live stream, unless the window only records.
    fn start_readings(&mut self) {
        // A window that only records starts no thread; every other window, including the
        // hidden test one, needs the readings.
        if self.recorded.is_some() && self.smoke.is_none() {
            return;
        }
        self.maintain(self.minimized);
    }

    /// Notes an action in a window that only records.
    /// Returns true when the action must not be carried out.
    fn only_record(&mut self, action: Recorded) -> bool {
        let Some(record) = &mut self.recorded else {
            return false;
        };
        record.push(action);
        true
    }

    fn say(&mut self, text: impl Into<String>, tone: Tone) {
        self.footer = Footer::new(text, tone);
    }

    fn command(&mut self, command: Command) {
        self.act(Action::Command(command));
    }

    /// Runs an action, or asks first when it wants a confirmation.
    fn act(&mut self, action: Action) {
        match action.question() {
            Some(question) => {
                self.say(question, Tone::Neutral);
                self.pending = Some(action);
            }
            None => action.start(self),
        }
    }

    /// Opens the client's hardware test in a console window of its own.
    fn hardware_test(&mut self) {
        if self.only_record(Recorded::HardwareTest) {
            return;
        }
        let opened = std::process::Command::new(cli::CLIENT)
            .arg("hwtest")
            .creation_flags(win::OWN_CONSOLE)
            .spawn();
        match opened {
            Ok(_) => self.say(
                "Окно проверки железа открыто. Ответьте на его вопросы там.",
                Tone::Good,
            ),
            Err(error) => self.say(format!("Не удалось открыть: {error}"), Tone::Bad),
        }
    }

    fn start(&mut self, command: Command) {
        if self.recorded.is_some() {
            self.only_record(Recorded::Command(command));
            return;
        }
        self.say(
            format!(
                "Выполняется: {} …",
                cli::display_args(&command.argument_list())
            ),
            Tone::Neutral,
        );
        self.busy = true;
        self.spawn(move || {
            let result = cli::run(&command.argument_list(), COMMAND_TIMEOUT);
            Msg::Command { command, result }
        });
    }

    fn refresh(&mut self) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        self.last_refresh = Some(Instant::now());
        self.spawn(|| Msg::State(Box::new(snapshot::read().state)));
    }

    /// Starts the daemon's stream of temperatures and fan speeds.
    fn start_stream(&mut self) {
        let started = cli::start_monitoring(Duration::from_secs(1))
            .ok()
            .and_then(|mut child| {
                let stdout = child.stdout.take()?;
                Some((child, stdout))
            });
        // Without the stream the readings come from the one-shot commands every 15 seconds.
        let Some((child, stdout)) = started else {
            return;
        };
        // The child holds the input pipe; it is kept so that the client does not see its end.
        self.stream = Some(child);
        let sender = self.sender.clone();
        let ctx = self.ctx.clone();
        // A thread that cannot be started simply never answers; the readings then come from
        // the one-shot commands.
        let _ = thread::spawn(move || {
            read_stream(BufReader::new(stdout), |line| {
                if sender.send(Msg::Live(line, Instant::now())).is_err() {
                    return false;
                }
                ctx.request_repaint();
                true
            });
            let _ = sender.send(Msg::StreamEnded);
            ctx.request_repaint();
        });
    }

    fn load_journal(&mut self) {
        self.journal_loading = true;
        self.spawn(|| {
            let text = Journal::next_to_program().map_or_else(
                || "Лог пока пуст.".to_owned(),
                |journal| {
                    journal
                        .tail(JOURNAL_LINES)
                        .unwrap_or_else(|error| format!("Не удалось прочитать лог: {error:#}"))
                },
            );
            Msg::Journal(text)
        });
    }

    fn read_task_state(&mut self) {
        self.spawn(|| Msg::TaskState(tasks::task_state()));
    }

    fn start_watcher(&mut self) {
        if self.only_record(Recorded::WatcherStarted) {
            return;
        }
        self.busy = true;
        self.say("Наблюдатель запускается…", Tone::Neutral);
        self.spawn(|| {
            let result = std::env::current_exe()
                .map_err(|error| format!("не найдена сама программа: {error}"))
                .and_then(|program| tasks::watcher_start(&program));
            Msg::WatcherStarted(result)
        });
    }

    fn stop_watcher(&mut self) {
        if self.only_record(Recorded::WatcherStopped) {
            return;
        }
        self.busy = true;
        self.say("Наблюдатель останавливается…", Tone::Neutral);
        self.spawn(|| Msg::WatcherStopped(tasks::watcher_stop()));
    }

    fn install_task(&mut self) {
        if self.only_record(Recorded::TaskInstalled) {
            return;
        }
        self.busy = true;
        self.say("Задача создаётся…", Tone::Neutral);
        self.spawn(|| {
            let result = std::env::current_exe()
                .map_err(|error| format!("не найдена сама программа: {error}"))
                .and_then(|program| tasks::install(&program));
            Msg::TaskInstalled(result)
        });
    }

    fn remove_task(&mut self) {
        if self.only_record(Recorded::TaskRemoved) {
            return;
        }
        self.busy = true;
        self.say("Задача удаляется…", Tone::Neutral);
        self.spawn(|| Msg::TaskRemoved(tasks::remove()));
    }

    fn sync_ring(&mut self) {
        if self.only_record(Recorded::RingSync) {
            return;
        }
        self.busy = true;
        self.say("Применяю правило кольца…", Tone::Neutral);
        self.spawn(|| Msg::RingSync(watcher::sync_ring()));
    }

    fn handle(&mut self, message: Msg) {
        match message {
            Msg::Live(line, received) => {
                if self.state.apply_live(&line) {
                    self.live_lines += 1;
                    self.history.push(received, &self.state);
                }
            }
            Msg::StreamEnded => {
                self.history.interrupt();
                self.stream = None;
            }
            Msg::State(state) => {
                self.refreshing = false;
                self.state = *state;
                self.watcher_running = tasks::watcher_running();
                if !self.charge_edited {
                    if let Some(min) = self.state.charge_min.filter(|min| (20..99).contains(min)) {
                        self.charge_min = min;
                    }
                    if let Some(max) = self.state.charge_max.filter(|max| (21..=100).contains(max))
                    {
                        self.charge_max = max;
                    }
                }
                // The daemon may have been restarted: try the stream again.
                if self.stream.is_none() {
                    self.start_stream();
                }
                if !self.ready {
                    self.ready = true;
                    self.say("Готово.", Tone::Good);
                }
            }
            Msg::Command { command, result } => {
                self.busy = false;
                match cli::failure_reason(&result) {
                    None => {
                        self.say(command.ok_text, Tone::Good);
                        if command.refresh_after {
                            self.refresh();
                        }
                    }
                    Some(_) => {
                        if command.from_tray {
                            self.ctx
                                .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                            self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        }
                        self.say(cli::failure_text(&result), Tone::Bad);
                    }
                }
            }
            Msg::Output { text, footer } => {
                self.busy = false;
                self.service_output = text;
                self.footer = footer;
            }
            Msg::WatcherStarted(Ok(())) => {
                self.busy = false;
                self.watcher_running = true;
                self.say(
                    "Наблюдатель работает: кольцо выключено без зарядки, дышит на зарядке.",
                    Tone::Good,
                );
                self.load_journal();
                self.read_task_state();
            }
            Msg::WatcherStarted(Err(reason)) => {
                self.busy = false;
                self.say(format!("Не удалось запустить: {reason}"), Tone::Bad);
            }
            Msg::WatcherStopped(Ok(())) => {
                self.busy = false;
                self.watcher_running = false;
                self.say(
                    "Наблюдатель остановлен. Кольцо останется в текущем состоянии до следующей смены настроек.",
                    Tone::Good,
                );
            }
            Msg::WatcherStopped(Err(reason)) => {
                self.busy = false;
                self.say(format!("Не удалось остановить: {reason}"), Tone::Bad);
            }
            Msg::TaskInstalled(Ok(())) => {
                self.say("Задача создана, наблюдатель запускается…", Tone::Neutral);
                self.read_task_state();
                self.start_watcher();
            }
            Msg::TaskInstalled(Err(reason)) => {
                self.busy = false;
                self.say(format!("Не удалось создать задачу: {reason}"), Tone::Bad);
            }
            Msg::TaskRemoved(Ok(())) => {
                self.busy = false;
                self.say("Автозапуск выключен.", Tone::Good);
                self.read_task_state();
            }
            Msg::TaskRemoved(Err(reason)) => {
                self.busy = false;
                self.say(format!("Не удалось удалить задачу: {reason}"), Tone::Bad);
            }
            Msg::TaskState(state) => self.task_state = Some(state),
            Msg::Journal(text) => {
                self.journal_loading = false;
                self.journal = text;
            }
            Msg::RingSync(Ok(source)) => {
                self.busy = false;
                let status = match source {
                    PowerSource::Ac => "Кольцо: медленное дыхание от сети.",
                    PowerSource::Battery => "Кольцо выключено при работе от батареи.",
                };
                self.say(status, Tone::Good);
                self.load_journal();
                self.refresh();
            }
            Msg::RingSync(Err(reason)) => {
                self.busy = false;
                self.say(reason, Tone::Bad);
                self.load_journal();
            }
        }
    }

    // ----- drawing -----

    /// Ends the hidden self-test: writes its report and closes the window.
    fn close_and_report(&mut self) {
        let Some(smoke) = self.smoke.as_ref() else {
            return;
        };
        let healthy = smoke.frames >= 3 && self.ready;
        // The cost of a frame is measured after the first frames, so that starting up does not count.
        let cost = match (win::process_load(), smoke.after_start) {
            (now, Some(then)) if smoke.frames > Smoke::SETTLED_FRAMES => format!(
                "processor {:.2} ms per drawn frame (over {} frames); memory: working set {:.1} MB ({} MB once started), private {:.1} MB",
                (now.map_or(0.0, |load| load.cpu_seconds) - then.cpu_seconds) * 1000.0
                    / f64::from(smoke.frames - Smoke::SETTLED_FRAMES),
                smoke.frames - Smoke::SETTLED_FRAMES,
                now.map_or(0.0, |load| load.working_set as f64) / 1_048_576.0,
                then.working_set as f64 / 1_048_576.0,
                now.map_or(0.0, |load| load.private as f64) / 1_048_576.0,
            ),
            _ => String::from("processor and memory use not available"),
        };
        let report = format!(
            "{}: frames drawn {}, state updates {}, inputs from the user {}, first readings {}, live lines {}, status {:?}, state {:?}\nbackend {}\n{cost}\n",
            if healthy { "PASS" } else { "FAIL" },
            smoke.frames,
            smoke.ticks,
            smoke.inputs,
            self.ready,
            self.live_lines,
            self.footer.text,
            self.state,
            smoke.backend
        );
        // The report is the only thing this test produces, so there is nobody left to tell
        // when it cannot be written.
        let _ = std::fs::write(&smoke.report, report);
        self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Handles whatever the worker threads reported since the last frame.
    fn pump(&mut self) {
        while let Ok(message) = self.receiver.try_recv() {
            self.handle(message);
        }
    }

    /// Starts the readings on the first frame and keeps them current.
    fn maintain(&mut self, minimized: bool) {
        if !self.begun {
            self.begun = true;
            self.start_stream();
            self.refresh();
            return;
        }
        // A minimized window shows nothing, so the slower readings pause until it is back.
        if minimized || self.refreshing {
            return;
        }
        let remaining = self.last_refresh.map_or(Duration::ZERO, |last| {
            REFRESH_EVERY.saturating_sub(last.elapsed())
        });
        if remaining.is_zero() {
            self.refresh();
        } else {
            // Wake even when there is no mouse input and monitoring is unavailable.
            self.ctx.request_repaint_after(remaining);
        }
    }

    /// Draws the whole window. Returns what the page used and what it had room for.
    pub fn draw(&mut self, ui: &mut Ui) -> (egui::Rect, egui::Rect) {
        theme::header_panel(ui, |ui| self.header(ui));
        theme::navigation_panel(ui, |ui| {
            for (name, page) in PAGES {
                let group = match page {
                    Page::Status => Some("ОБЗОР"),
                    Page::Power => Some("УПРАВЛЕНИЕ"),
                    Page::Ring => Some("АВТОМАТИЗАЦИЯ"),
                    Page::Service => Some("ДИАГНОСТИКА"),
                    _ => None,
                };
                if let Some(group) = group {
                    if page != Page::Status {
                        ui.add_space(7.0);
                    }
                    theme::label_colored(ui, group, theme::MUTED);
                }
                if theme::navigation_button(ui, name, page == self.page).clicked() {
                    self.open(page);
                }
            }
        });
        theme::status_panel(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(&self.footer.text).color(self.footer.tone.color()))
                    .truncate(),
            );
        });
        // The page is drawn as one group so that its extent can be measured.
        let (used, room) =
            theme::page_panel(ui, |ui| ui.vertical(|ui| self.page(ui)).response.rect);
        self.confirmation(ui);
        (used, room)
    }

    /// Persistent identity and a compact summary while navigating the controls.
    fn header(&self, ui: &mut Ui) {
        ui.horizontal_centered(|ui| {
            ui.vertical(|ui| {
                ui.label(theme::bold("Lecoo Control").size(23.0));
                let (status, color) = if self.state.reachable {
                    ("●  Служба подключена", theme::GOOD)
                } else if self.ready {
                    ("●  Служба не отвечает", theme::BAD)
                } else {
                    ("○  Чтение состояния…", theme::MUTED)
                };
                theme::label_colored(ui, status, color);
            });
            if self.state.reachable {
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    theme::badge(
                        ui,
                        &format!("ЦП  {}", logic::value(self.state.cpu_temp, "°C")),
                    )
                    .on_hover_text(logic::live_text(&self.state));
                    theme::badge(ui, self.state.profile.as_deref().unwrap_or("Профиль —"));
                    theme::badge(
                        ui,
                        &format!(
                            "{} · {}",
                            power::source_text(PowerSource::now()),
                            logic::value(self.state.battery_pct, "%")
                        ),
                    );
                });
            }
        });
    }

    /// A modal blocks input to the settings behind it. Escape cancels, never applies.
    fn confirmation(&mut self, ui: &mut Ui) {
        let Some(question) = self.pending.as_ref().and_then(Action::question) else {
            return;
        };
        let mut answer = None;
        let id = egui::Id::unique("confirm_hardware_action");
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).fade_in(false))
            .frame(
                egui::Frame::new()
                    .fill(theme::CARD)
                    .stroke(egui::Stroke::new(1.0, theme::BORDER))
                    .corner_radius(12)
                    .inner_margin(20),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width(420.0);
                ui.label(theme::bold("Подтверждение действия").size(18.0));
                theme::question(ui, &question);
                ui.horizontal(|ui| {
                    if theme::dialog_choice(ui, "Нет")
                        .on_hover_text("Отмена · Esc")
                        .clicked()
                    {
                        answer = Some(false);
                    }
                    if theme::dialog_choice(ui, "Да").clicked() {
                        answer = Some(true);
                    }
                });
            });
        if modal.should_close() {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                if let Some(action) = self.pending.take() {
                    action.start(self);
                }
            }
            Some(false) => {
                self.pending = None;
                self.say("Отменено.", Tone::Neutral);
            }
            None => {}
        }
    }
}

impl eframe::App for App {
    /// The state of the window: the answers of the client and the readings that are due.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.pump();
        self.history.prune(Instant::now());
        if self.page == Page::History {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        while let Some(action) = self
            .tray
            .as_ref()
            .and_then(|tray| tray.actions.try_recv().ok())
        {
            match action {
                tray::Action::Open => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                tray::Action::Profile(argument, name) if !self.busy && self.pending.is_none() => {
                    let mut command =
                        Command::new(format!("Профиль {name} применён."), &["power", argument]);
                    command.from_tray = true;
                    self.command(command);
                }
                tray::Action::Profile(..) => {
                    self.say(
                        "Профиль не изменён: дождитесь завершения текущего действия.",
                        Tone::Neutral,
                    );
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                tray::Action::Exit => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
        }
        // A minimized window shows nothing, so the slower readings pause until it is back.
        self.minimized = ctx.input(|input| input.viewport().minimized.unwrap_or(false));
        // Every window keeps its readings current: the plain window the user opens, and the
        // test windows which must read without anybody clicking in them.
        self.start_readings();
        if let Some(smoke) = &mut self.smoke {
            smoke.ticks += 1;
            if smoke.backend.is_empty() {
                smoke.backend = format!(
                    "{:?}, window outer position {:?}, visible: {}",
                    frame.info(),
                    frame.winit_window().map(|window| window.outer_position()),
                    frame
                        .winit_window()
                        .and_then(|window| window.is_visible())
                        .map_or("unknown", |visible| if visible { "yes" } else { "no" })
                );
            }
            if smoke.started.elapsed() >= smoke.runs_for {
                self.close_and_report();
            } else {
                // Nobody looks at the test window, so it has to ask for its frames itself.
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
        if let Some(smoke) = &mut self.smoke {
            smoke.frames += 1;
            // A hidden window must not receive anything from the user; count what arrives.
            smoke.inputs += ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter(|event| {
                        matches!(
                            event,
                            egui::Event::PointerButton { pressed: true, .. }
                                | egui::Event::Key { pressed: true, .. }
                        )
                    })
                    .count() as u32
            });
            if smoke.frames == Smoke::SETTLED_FRAMES {
                smoke.after_start = win::process_load();
            }
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        theme::WINDOW.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // The client ends by itself when the process goes away and its input pipe closes;
        // ending it here only makes it immediate.
        if let Some(stream) = self.stream.as_mut() {
            // Nothing can be done about a client that refuses to end.
            let _ = stream.kill();
            let _ = stream.wait();
        }
    }
}

/// The CLI overwrites its terminal row with CR; it does not end each reading with LF.
fn read_stream(mut input: impl BufRead, mut forward: impl FnMut(String) -> bool) {
    let mut record = Vec::new();
    while let Ok(bytes) = input.fill_buf() {
        if bytes.is_empty() {
            break;
        }
        let end = bytes.iter().position(|byte| matches!(byte, b'\r' | b'\n'));
        let size = end.unwrap_or(bytes.len());
        record.extend_from_slice(&bytes[..size]);
        input.consume(size + usize::from(end.is_some()));
        if end.is_some() && !record.is_empty() {
            if !forward(String::from_utf8_lossy(&record).into_owned()) {
                return;
            }
            record.clear();
        }
    }
    if !record.is_empty() {
        forward(String::from_utf8_lossy(&record).into_owned());
    }
}
