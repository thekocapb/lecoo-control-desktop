//! Tests that press the buttons of the window without showing it.
//!
//! The window is drawn into an egui context that has no screen, and "clicks" are fed to it as
//! input events. A recording window notes what it would do instead of doing it, so nothing
//! here touches the laptop — except the last test, which is switched off by default and then
//! only re-applies the settings that are active anyway.

use egui::{Event, PointerButton, Pos2, Rect};

use super::{App, COMMAND_TIMEOUT, Command, PAGE_NAMES, Recorded, theme};
use crate::{
    cli,
    shots::sample_state,
    snapshot,
    state::{DeviceState, FanMode, KeyboardLight, OverheatAlarm, RingMode},
};

/// The window, drawn without a screen.
struct Headless {
    context: egui::Context,
    app: App,
    /// How many recorded actions were already looked at.
    seen: usize,
}

impl Headless {
    /// A recording window that shows the page with this number.
    fn new(state: DeviceState, page: usize) -> Self {
        let context = egui::Context::default();
        theme::install(&context);
        let mut app = App::recording(state);
        app.show_page(page);
        let mut window = Self {
            context,
            app,
            seen: 0,
        };
        window.settle();
        window
    }

    /// Draws one frame with the given input and returns what was drawn.
    fn frame(&mut self, events: Vec<Event>) -> Vec<theme::Drawn> {
        theme::start_tracing();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, theme::WINDOW_SIZE)),
            events,
            ..Default::default()
        };
        let mut output = self.context.run_ui(input, |ui| {
            self.app.draw(ui);
        });
        // egui insists that its texture changes are acknowledged before they are dropped.
        output.textures_delta.clear();
        theme::finish_tracing()
    }

    /// Draws until the layout has settled and returns what was drawn last.
    fn settle(&mut self) -> Vec<theme::Drawn> {
        (0..3)
            .map(|_| self.frame(Vec::new()))
            .last()
            .unwrap_or_default()
    }

    /// What the window wanted to do since the last look.
    fn wanted(&mut self) -> Vec<Recorded> {
        let done = self.app.recorded()[self.seen..].to_vec();
        self.seen = self.app.recorded().len();
        done
    }

    /// Clicks at `at`.
    fn click(&mut self, at: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(true)]);
        self.frame(vec![button(false)]);
    }

    /// Presses the `nth` button (counted from 0) with this text and returns what the window
    /// wanted to do.
    fn press_nth(&mut self, text: &str, nth: usize) -> Vec<Recorded> {
        let at = center(&self.settle(), "button", text, nth);
        self.click(at);
        self.wanted()
    }

    /// Presses the first button with this text.
    fn press(&mut self, text: &str) -> Vec<Recorded> {
        self.press_nth(text, 0)
    }

    /// Presses one of the page buttons on the left.
    fn open(&mut self, text: &str) {
        let at = center(&self.settle(), "nav", text, 0);
        self.click(at);
    }

    /// Presses the "Да" of the confirmation dialog.
    fn confirm(&mut self) -> Vec<Recorded> {
        self.press("Да")
    }

    /// True while the confirmation dialog is open.
    fn asks(&self) -> bool {
        self.app.pending.is_some()
    }
}

/// The middle of the `nth` widget of a kind that says `text`.
fn center(widgets: &[theme::Drawn], kind: &str, text: &str, nth: usize) -> Pos2 {
    widgets
        .iter()
        .filter(|widget| widget.kind == kind && widget.text == text)
        .map(|widget| widget.rect.center())
        .nth(nth)
        .unwrap_or_else(|| {
            panic!(
                "no {kind} {text:?} number {nth} in {:?}",
                widgets
                    .iter()
                    .map(|w| (&w.kind, &w.text))
                    .collect::<Vec<_>>()
            )
        })
}

/// The command the window is expected to send.
fn sends(args: &[&str], ok_text: &str) -> Recorded {
    Recorded::Command(Command::new(ok_text, args))
}

/// The command the window is expected to send without reading the state again afterwards.
fn flashes(args: &[&str], ok_text: &str) -> Recorded {
    Recorded::Command(Command::new(ok_text, args).without_refresh())
}

/// The text the window is expected to read.
fn reads(args: &[&str]) -> Recorded {
    Recorded::Read(args.iter().map(|argument| (*argument).to_owned()).collect())
}

/// The command the window is expected to send once the user answered "Да" to `question`.
fn asks_first(question: &str, args: &[&str], ok_text: &str) -> Recorded {
    Recorded::Command(Command::new(ok_text, args).confirm(question))
}

const CPU_FULL: &str = "Вентилятор ЦП будет всегда крутиться на полную. Включить?";
const GPU_FULL: &str = "Вентилятор ГП будет всегда крутиться на полную. Включить?";
const TURBO: &str = "Турбо — максимальные обороты без ограничений, режим помечен разработчиками как небезопасный. Включить?";

#[test]
fn a_plain_window_starts_its_readings_on_its_own() {
    // The bug the eye-check found on the real screen: a window nobody touched stayed on
    // "Чтение состояния…" forever, and the "Обновить сейчас" button was never drawn.
    let mut app = App::for_show(egui::Context::default(), sample_state());
    assert!(
        !app.readings_started(),
        "nothing is read before the first frame"
    );
    // The state pass runs before every frame; that is where the readings have to start.
    let mut logic = |ctx: &egui::Context| app.start_of_frame(ctx);
    let context = egui::Context::default();
    logic(&context);
    assert!(
        app.readings_started(),
        "the first frame must set the readings going"
    );
    assert!(app.state_is_coming(), "and ask for the state");
}

#[test]
fn power_buttons_switch_the_profile() {
    let mut window = Headless::new(sample_state(), 1);
    assert_eq!(
        window.press("Silent — тихий"),
        [sends(&["power", "silent"], "Профиль Silent применён.")]
    );
    assert_eq!(
        window.press("Default — обычный"),
        [sends(&["power", "default"], "Профиль Default применён.")]
    );
    assert_eq!(
        window.press("Performance — мощный"),
        [sends(&["power", "perf"], "Профиль Performance применён.")]
    );
}

#[test]
fn charge_buttons_set_the_limit() {
    let mut window = Headless::new(sample_state(), 2);
    assert_eq!(
        window.press("Full — до 100 %"),
        [sends(
            &["charge", "full"],
            "Лимит зарядки: Full — до 100 %."
        )]
    );
    assert_eq!(
        window.press("High — 90–95 %"),
        [sends(&["charge", "high"], "Лимит зарядки: High — 90–95 %.")]
    );
    assert_eq!(
        window.press("Balanced — 70–80 %"),
        [sends(
            &["charge", "balanced"],
            "Лимит зарядки: Balanced — 70–80 %."
        )]
    );
    assert_eq!(
        window.press("Lifespan — 55–60 %"),
        [sends(
            &["charge", "lifespan"],
            "Лимит зарядки: Lifespan — 55–60 %."
        )]
    );
    assert_eq!(
        window.press("Desk — 40–50 %"),
        [sends(&["charge", "desk"], "Лимит зарядки: Desk — 40–50 %.")]
    );
    // The fields of "Свой диапазон" start from the limits that are active now (55–60).
    assert_eq!(
        window.press("Применить диапазон"),
        [sends(
            &["charge", "--min", "55", "--max", "60"],
            "Лимит зарядки: 55–60 %."
        )]
    );
}

#[test]
fn an_impossible_charge_range_is_refused_before_it_is_sent() {
    let mut window = Headless::new(sample_state(), 2);
    window.app.charge_min = 80;
    window.app.charge_max = 70;
    assert!(window.press("Применить диапазон").is_empty());
    assert_eq!(
        window.app.footer.text,
        "Неверный диапазон: минимум должен быть меньше максимума."
    );
}

#[test]
fn fan_buttons_set_the_mode_and_ask_before_full_or_turbo() {
    let mut window = Headless::new(sample_state(), 3);
    assert_eq!(
        window.press_nth("Авто", 0),
        [sends(&["fan", "cpu", "auto"], "Вентилятор ЦП: автоматика.")]
    );
    assert_eq!(
        window.press_nth("Авто", 1),
        [sends(&["fan", "gpu", "auto"], "Вентилятор ГП: автоматика.")]
    );
    assert_eq!(
        window.press("Оба: авто"),
        [sends(
            &["fan", "both", "auto"],
            "Оба вентилятора: автоматика."
        )]
    );

    assert!(window.press_nth("Максимум", 0).is_empty());
    assert!(window.asks());
    assert_eq!(
        window.confirm(),
        [asks_first(
            CPU_FULL,
            &["fan", "cpu", "full"],
            "Вентилятор ЦП: максимум."
        )]
    );
    assert!(!window.asks());

    assert!(window.press_nth("Максимум", 1).is_empty());
    assert_eq!(
        window.confirm(),
        [asks_first(
            GPU_FULL,
            &["fan", "gpu", "full"],
            "Вентилятор ГП: максимум."
        )]
    );
    assert!(window.press_nth("Турбо", 0).is_empty());
    assert_eq!(
        window.confirm(),
        [asks_first(
            TURBO,
            &["fan", "cpu", "turbo"],
            "Вентилятор ЦП: турбо."
        )]
    );
    assert!(window.press_nth("Турбо", 1).is_empty());
    assert_eq!(
        window.confirm(),
        [asks_first(
            TURBO,
            &["fan", "gpu", "turbo"],
            "Вентилятор ГП: турбо."
        )]
    );

    assert!(window.press("Оба: максимум").is_empty());
    assert!(window.asks());
    assert!(window.press("Нет").is_empty());
    assert!(!window.asks());
    assert!(window.press("Оба: турбо").is_empty());
    assert_eq!(
        window.confirm(),
        [asks_first(
            TURBO,
            &["fan", "both", "turbo"],
            "Оба вентилятора: турбо."
        )]
    );

    assert!(window.press("Применить скорость").is_empty());
    assert_eq!(
        window.confirm(),
        [asks_first(
            "При фиксированной скорости контроллер перестаёт повышать обороты при нагреве. Применить 150 из 255?",
            &["fan", "cpu", "custom", "150"],
            "Вентиляторы (ЦП): постоянная скорость 150 из 255."
        )]
    );
}

#[test]
fn light_buttons_set_the_keyboard_and_the_ring() {
    let mut window = Headless::new(sample_state(), 4);
    assert_eq!(
        window.press_nth("Выкл", 0),
        [sends(&["kbd", "off"], "Подсветка клавиатуры выключена.")]
    );
    assert_eq!(
        window.press("Слабая"),
        [sends(&["kbd", "low"], "Подсветка клавиатуры: слабая.")]
    );
    assert_eq!(
        window.press("Средняя"),
        [sends(&["kbd", "medium"], "Подсветка клавиатуры: средняя.")]
    );
    assert_eq!(
        window.press("Яркая"),
        [sends(&["kbd", "high"], "Подсветка клавиатуры: яркая.")]
    );
    assert_eq!(
        window.press("Применить"),
        [sends(
            &["kbd", "custom", "100"],
            "Подсветка клавиатуры: уровень 100 из 255."
        )]
    );

    assert_eq!(
        window.press("Авто"),
        [sends(&["led", "auto"], "Кольцо: автоматика контроллера.")]
    );
    assert_eq!(
        window.press_nth("Выкл", 1),
        [sends(&["led", "custom", "0"], "Кольцо выключено.")]
    );
    window.app.ring_level = 137;
    assert_eq!(
        window.press("Применить к кольцу"),
        [sends(
            &["led", "custom", "137"],
            "Яркость кольца применена."
        )]
    );
    assert_eq!(
        window.press("Включить дыхание"),
        [sends(
            &["led", "breath", "sleep"],
            "Кольцо: дыхание «sleep» (25 %)."
        )]
    );
    assert_eq!(
        window.press("Мигнуть"),
        [flashes(
            &["led", "flash", "alert", "--for", "2"],
            "Вспышка «alert» на 2 с."
        )]
    );
}

#[test]
fn sleep_ring_controls_send_separate_sleep_commands() {
    let mut window = Headless::new(sample_state(), 4);
    let tab = center(&window.settle(), "tab", "Кольцо во сне", 0);
    window.click(tab);
    assert!(window.wanted().is_empty());
    let bottom = center(&window.settle(), "button", "Применить дыхание во сне", 0);
    assert!(
        bottom.y < theme::WINDOW_SIZE.y,
        "expanded settings must be reachable"
    );
    assert_eq!(
        window.press("Во сне: авто"),
        [sends(&["led", "sleep", "auto"], "Кольцо во сне: авто.")]
    );
    assert_eq!(
        window.press("Во сне: выкл"),
        [sends(
            &["led", "sleep", "custom", "0"],
            "Кольцо во сне: выключено."
        )]
    );
    window.app.sleep_level = 31;
    assert_eq!(
        window.press("Применить яркость сна"),
        [sends(
            &["led", "sleep", "custom", "31"],
            "Яркость кольца во сне применена."
        )]
    );
    window.app.sleep_breath = "sonar";
    assert_eq!(
        window.press("Применить дыхание во сне"),
        [sends(
            &["led", "sleep", "breath", "sonar"],
            "Дыхание кольца во сне применено."
        )]
    );
}

#[test]
fn monitoring_records_handle_terminal_carriage_returns_and_partial_reads() {
    let input = "Запуск\n\rЦП: 49°C, Сис: 36°C | Кулеры: 2542 об/мин (ЦП), 2925 об/мин (ГП)\rЦП: 50°C, Сис: 37°C | Кулеры: 0 об/мин (ЦП), 0 об/мин (ГП)\r\n";
    let mut state = DeviceState::default();
    let mut readings = Vec::new();
    super::read_stream(
        std::io::BufReader::with_capacity(3, input.as_bytes()),
        |line| {
            if state.apply_live(&line) {
                readings.push((state.cpu_temp, state.gpu_rpm));
            }
            true
        },
    );
    assert_eq!(readings, [(Some(49), Some(2925)), (Some(50), Some(0))]);
}

#[test]
fn ring_page_controls_the_watcher_and_its_logon_task() {
    let mut window = Headless::new(sample_state(), 5);
    // The watcher runs, so only stopping is offered.
    assert!(window.press("Включить наблюдателя").is_empty());
    assert_eq!(
        window.press("Выключить наблюдателя"),
        [Recorded::WatcherStopped]
    );
    assert_eq!(window.press("Применить сейчас"), [Recorded::RingSync]);
    assert_eq!(window.press("Включить"), [Recorded::TaskInstalled]);
    assert_eq!(window.press("Выключить"), [Recorded::TaskRemoved]);

    window.app.watcher_running = false;
    assert!(window.press("Выключить наблюдателя").is_empty());
    assert_eq!(
        window.press("Включить наблюдателя"),
        [Recorded::WatcherStarted]
    );
}

#[test]
fn service_page_reads_and_changes_the_alarm() {
    let mut window = Headless::new(sample_state(), 6);
    assert_eq!(
        window.press("Настройки службы"),
        [reads(&["daemon", "settings", "read"])]
    );
    assert_eq!(window.press("О контроллере"), [reads(&["info"])]);

    assert!(window.press("Отключить телеметрию").is_empty());
    assert!(window.asks());
    assert_eq!(
        window.confirm(),
        [asks_first(
            "Отключить отправку анонимной телеметрии разработчикам Lecoo Control Center?",
            &["daemon", "telemetry", "disable"],
            "Телеметрия отключена."
        )]
    );

    assert!(window.press("Проверка железа…").is_empty());
    assert_eq!(window.confirm(), [Recorded::HardwareTest]);

    assert_eq!(
        window.press("Включить (95 °C)"),
        [sends(
            &["daemon", "overheat", "on"],
            "Тревога перегрева включена, порог 95 °C."
        )]
    );
    assert_eq!(
        window.press("Отключить"),
        [sends(
            &["daemon", "overheat", "off"],
            "Тревога перегрева отключена."
        )]
    );

    // The field starts at 95 °C, which is the alarm that is already set: nothing is sent.
    assert!(window.press("Применить порог").is_empty());
    assert!(!window.asks());
    assert_eq!(window.app.footer.text, "Этот порог уже установлен.");

    // Another threshold is asked about first.
    window.app.alarm_threshold = 90;
    assert!(window.press("Применить порог").is_empty());
    assert_eq!(
        window.confirm(),
        [asks_first(
            "Тревога перегрева будет срабатывать, когда процессор нагреется до 90 °C. Применить?",
            &["daemon", "overheat", "90"],
            "Порог тревоги: 90 °C."
        )]
    );
}

#[test]
fn answering_no_closes_the_dialog_without_sending_anything() {
    let mut window = Headless::new(sample_state(), 6);
    assert!(window.press("Отключить телеметрию").is_empty());
    assert!(window.asks());
    assert!(window.press("Нет").is_empty());
    assert!(!window.asks());
    // The dialog is gone: its buttons are no longer drawn.
    let widgets = window.settle();
    assert!(!widgets.iter().any(|widget| widget.text == "Да"));
    assert_eq!(window.app.footer.text, "Отменено.");
}

#[test]
fn escape_dismisses_confirmation_without_sending_the_command() {
    let mut window = Headless::new(sample_state(), 6);
    assert!(window.press("Отключить телеметрию").is_empty());
    window.settle();
    window.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }]);
    assert!(!window.asks());
    assert!(window.wanted().is_empty());
    assert_eq!(window.app.footer.text, "Отменено.");
}

#[test]
fn navigation_opens_the_pages() {
    let mut window = Headless::new(sample_state(), 0);
    for (index, name) in PAGE_NAMES.iter().enumerate() {
        window.open(name);
        assert_eq!(window.app.showing(), index, "after pressing {name}");
    }
    let widgets = window.settle();
    for (index, name) in PAGE_NAMES.iter().enumerate() {
        assert_eq!(
            widgets
                .iter()
                .filter(|w| w.kind == "nav" && w.text == *name)
                .count(),
            1
        );
        let open = widgets
            .iter()
            .find(|w| w.kind == "nav" && w.text == *name)
            .is_some_and(|w| w.active);
        assert_eq!(
            open,
            index == PAGE_NAMES.len() - 1,
            "{name} is marked as open"
        );
    }
}

/// The buttons that are drawn as the setting active now, in drawing order.
fn active_buttons(window: &mut Headless) -> Vec<String> {
    window
        .settle()
        .iter()
        .filter(|widget| widget.kind == "button" && widget.active)
        .map(|widget| widget.text.clone())
        .collect()
}

#[test]
fn the_settings_of_the_laptop_are_the_buttons_drawn_as_active() {
    // For every page: which buttons show the state from `sample_state` (Silent, 55–60 %, both
    // fans on auto, keyboard low, ring off, alarm at 95 °C).
    let expected: [Vec<&str>; PAGE_NAMES.len()] = [
        vec![],
        vec!["Silent — тихий"],
        vec!["Lifespan — 55–60 %"],
        vec!["Авто", "Авто", "Оба: авто"],
        vec!["Слабая", "Выкл"],
        vec![],
        vec!["Включить (95 °C)"],
        vec![],
    ];
    for page in 0..PAGE_NAMES.len() {
        let mut window = Headless::new(sample_state(), page);
        assert_eq!(
            active_buttons(&mut window),
            expected[page],
            "page {}",
            PAGE_NAMES[page]
        );
    }

    // Another state moves the highlight with it. A breathing ring is none of the two buttons.
    let mut other = sample_state();
    other.profile = Some("Performance".to_owned());
    other.charge_full = true;
    other.fan_gpu = FanMode::Full;
    other.keyboard = KeyboardLight::Off;
    other.ring = RingMode::Breath(Some("sleep"));
    other.alarm = OverheatAlarm::Off;
    for (page, buttons) in [
        (1, vec!["Performance — мощный"]),
        (2, vec!["Full — до 100 %"]),
        (3, vec!["Авто", "Максимум"]),
        (4, vec!["Выкл"]),
        (6, vec!["Отключить"]),
    ] {
        let mut window = Headless::new(other.clone(), page);
        assert_eq!(
            active_buttons(&mut window),
            buttons,
            "other state, page {page}"
        );
    }
    other.ring = RingMode::Auto;
    assert_eq!(
        active_buttons(&mut Headless::new(other, 4)),
        ["Выкл", "Авто"]
    );
}

/// The settings a click must never change: what the states before and after must agree on.
#[derive(Debug, PartialEq)]
struct Settings {
    profile: Option<String>,
    /// Whether the charge is unlimited and, if not, the limits.
    charge: (bool, Option<i32>, Option<i32>),
    fans: (FanMode, FanMode),
    keyboard: KeyboardLight,
    ring: RingMode,
    alarm: OverheatAlarm,
}

fn settings_of(state: &DeviceState) -> Settings {
    Settings {
        profile: state.profile.clone(),
        charge: (state.charge_full, state.charge_min, state.charge_max),
        fans: (state.fan_cpu, state.fan_gpu),
        keyboard: state.keyboard,
        ring: state.ring.clone(),
        alarm: state.alarm,
    }
}

/// Runs the recorded commands and readings against the real client. Only the buttons that show
/// the settings that are active now are pressed, so every command re-applies what is already
/// set and nothing changes — which is checked at the end.
#[test]
#[ignore = "talks to the real client, re-applying only what is set anyway: cargo test -- --ignored"]
fn active_buttons_reapply_the_current_settings_through_the_real_client() {
    let before = snapshot::read().state;
    assert!(before.reachable, "the service must answer for this test");

    for page in 0..PAGE_NAMES.len() {
        let mut window = Headless::new(before.clone(), page);
        eprintln!(
            "page {page}: active buttons {:?}",
            active_buttons(&mut window)
        );
        // Press every button that is drawn as the setting active now. The loop settles because
        // a press can change what the pages show.
        let mut pressed = Vec::new();
        loop {
            let active: Vec<Pos2> = window
                .settle()
                .iter()
                .filter(|widget| widget.kind == "button" && widget.active)
                .map(|widget| widget.rect.center())
                .filter(|at| !pressed.contains(at))
                .collect();
            if active.is_empty() {
                break;
            }
            for at in active {
                pressed.push(at);
                window.click(at);
            }
        }
        let actions = window.wanted();
        assert!(
            actions
                .iter()
                .all(|action| matches!(action, Recorded::Command(_))),
            "page {page}: active buttons never ask questions, but got {actions:?}"
        );
        for action in &actions {
            let Recorded::Command(command) = action else {
                continue;
            };
            eprintln!(
                "page {page}: {}",
                cli::display_args(&command.argument_list())
            );
            let attempt = cli::run(&command.argument_list(), COMMAND_TIMEOUT);
            assert_eq!(
                cli::failure_reason(&attempt),
                None,
                "page {page}: `{}` failed: {}",
                cli::display_args(&command.argument_list()),
                attempt
                    .as_ref()
                    .map(cli::first_error_line)
                    .unwrap_or_default()
            );
        }
    }

    // The two read-only buttons of the service page.
    let mut window = Headless::new(before.clone(), 6);
    for (name, args) in [
        ("Настройки службы", vec!["daemon", "settings", "read"]),
        ("О контроллере", vec!["info"]),
    ] {
        assert_eq!(window.press(name), [reads(&args)], "{name}");
        let attempt = cli::run(&args, COMMAND_TIMEOUT);
        let output = attempt.as_ref().expect("the client answers");
        assert!(
            output.success() && !output.stdout.trim().is_empty(),
            "{name}: {}",
            cli::failure_text(&attempt)
        );
    }

    let after = snapshot::read().state;
    assert_eq!(
        settings_of(&before),
        settings_of(&after),
        "the test changed a setting"
    );
}
