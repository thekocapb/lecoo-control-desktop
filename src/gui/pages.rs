//! The seven pages of the window, in the order of the buttons on the left.

use egui::{Frame, Margin, Ui};

use super::{Action, App, Command, FanTarget, Footer, Msg, Recorded, Tone, theme};
use crate::{
    cli, logic,
    power::{self, PowerSource},
    snapshot,
    state::{BREATHS, FanMode, KeyboardLight, OverheatAlarm, RingMode},
    tasks,
};

const TURBO_QUESTION: &str = "Турбо — максимальные обороты без ограничений, режим помечен разработчиками как небезопасный. Включить?";
/// Rows of the output box on the "Служба" page.
const SERVICE_ROWS: usize = 7;
/// Height of one line of the monospace font, for sizing the journal box.
const OUTPUT_LINE: f32 = 16.0;

impl App {
    /// Draws the open page.
    pub(super) fn page(&mut self, ui: &mut Ui) {
        match self.page {
            super::Page::Status => self.status_page(ui),
            super::Page::Power => self.power_page(ui),
            super::Page::Charge => self.charge_page(ui),
            super::Page::Fans => self.fans_page(ui),
            super::Page::Lights => self.lights_page(ui),
            super::Page::Ring => self.ring_page(ui),
            super::Page::Service => self.service_page(ui),
        }
    }

    /// A button that sends a command right away.
    fn pick(&mut self, ui: &mut Ui, text: &str, active: bool, ok_text: &str, args: &[&str]) {
        if theme::choice(ui, text, active).clicked() {
            self.command(Command::new(ok_text, args));
        }
    }

    /// A button that asks a question before it sends a command.
    fn ask(
        &mut self,
        ui: &mut Ui,
        text: &str,
        active: bool,
        question: &str,
        ok_text: &str,
        args: &[&str],
    ) {
        if theme::choice(ui, text, active).clicked() {
            self.command(Command::new(ok_text, args).confirm(question));
        }
    }

    // ----- page: status -----

    fn status_page(&mut self, ui: &mut Ui) {
        theme::title(ui, "Состояние ноутбука");
        if !self.state.reachable {
            let waiting = !self.ready;
            theme::note(
                ui,
                if waiting {
                    "Состояние читается…"
                } else {
                    "Служба Lecoo не отвечает, поэтому состояния нет. Проверьте службу на вкладке «Служба»."
                },
            );
            if !waiting && theme::choice(ui, "Обновить сейчас", false).clicked() {
                self.refresh();
            }
            return;
        }
        let state = &self.state;
        ui.columns_const(|[battery, profile, temperatures]| {
            status_tile(
                battery,
                "Батарея",
                &logic::value(state.battery_pct, "%"),
                state.battery_state.as_deref().unwrap_or("Нет данных"),
            );
            status_tile(
                profile,
                "Профиль",
                state.profile.as_deref().unwrap_or("—"),
                &format!("Лимит: {}", logic::charge_text(state)),
            );
            status_tile(
                temperatures,
                "Процессор",
                &logic::value(state.cpu_temp, "°C"),
                &format!("Система: {}", logic::value(state.system_temp, "°C")),
            );
        });
        ui.add_space(6.0);
        let watcher = if self.watcher_running {
            "работает"
        } else {
            "остановлен"
        };
        let autostart = self
            .task_state
            .map_or("не прочитан", tasks::TaskState::text);
        ui.columns_const(|[battery, device]| {
            theme::section(battery, "Питание и батарея");
            details(
                battery,
                &[
                    (
                        "Источник",
                        power::source_text(PowerSource::now()).to_owned(),
                    ),
                    (
                        "Оценка времени",
                        logic::text(state.battery_remaining.as_deref()),
                    ),
                    (
                        "Мощность и ток",
                        logic::text(state.battery_power.as_deref()),
                    ),
                    ("Ёмкость", logic::text(state.battery_capacity.as_deref())),
                    ("Энергия", logic::text(state.battery_energy.as_deref())),
                    ("Напряжение", logic::text(state.battery_voltage.as_deref())),
                    ("Здоровье", logic::text(state.battery_health.as_deref())),
                    (
                        "Циклы",
                        state
                            .battery_cycles
                            .map_or_else(|| "—".to_owned(), |value| value.to_string()),
                    ),
                ],
            );
            theme::section(device, "Устройство и служба");
            details(
                device,
                &[
                    ("Вентиляторы", logic::fans_text(state)),
                    (
                        "Клавиатура",
                        logic::keyboard_text(state.keyboard).to_owned(),
                    ),
                    ("Кольцо", logic::ring_text(&state.ring)),
                    ("Перегрев", logic::alarm_text(state.alarm)),
                    (
                        "Телеметрия",
                        logic::telemetry_text(state.telemetry).to_owned(),
                    ),
                    ("Наблюдатель", watcher.to_owned()),
                    ("Автозапуск", autostart.to_owned()),
                    (
                        "Версия службы",
                        logic::text(state.service_version.as_deref()),
                    ),
                ],
            );
        });

        ui.add_space(6.0);
        if theme::choice(ui, "Обновить сейчас", false).clicked() {
            self.refresh();
        }
        theme::note(
            ui,
            "Датчики обновляются каждую секунду при доступном потоке. Снимок состояния — каждые 15 секунд.",
        );
    }

    // ----- page: power -----

    fn power_page(&mut self, ui: &mut Ui) {
        theme::title(ui, "Профиль питания");
        theme::label_colored(
            ui,
            "Выберите баланс между шумом, автономностью и скоростью.",
            theme::MUTED,
        );
        ui.add_space(8.0);
        ui.columns_const(|[quiet, balance, performance]| {
            for (slot, (name, caption, args, explanation)) in [
                (
                    quiet,
                    (
                        "Silent",
                        "Silent — тихий",
                        "silent",
                        "Тише и экономнее. Для документов, браузера и работы от батареи.",
                    ),
                ),
                (
                    balance,
                    (
                        "Default",
                        "Default — обычный",
                        "default",
                        "Баланс шума и скорости. Для большинства повседневных задач.",
                    ),
                ),
                (
                    performance,
                    (
                        "Performance",
                        "Performance — мощный",
                        "perf",
                        "Максимальная мощность. Больше нагрев и расход батареи.",
                    ),
                ),
            ] {
                theme::control_card(slot, |ui| {
                    let active = self.state.profile.as_deref() == Some(name);
                    theme::label_colored(
                        ui,
                        if active {
                            "●  Активен сейчас"
                        } else {
                            "○  Доступен"
                        },
                        if active { theme::GOOD } else { theme::MUTED },
                    );
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 60.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_min_height(60.0);
                            theme::value(ui, explanation);
                        },
                    );
                    if theme::choice(ui, caption, active).clicked() {
                        self.command(Command::new(
                            format!("Профиль {name} применён."),
                            &["power", args],
                        ));
                    }
                });
            }
        });
    }

    // ----- page: charge -----

    fn charge_page(&mut self, ui: &mut Ui) {
        theme::title(ui, "Лимит зарядки батареи");
        let active = logic::active_charge_preset(&self.state);
        theme::label_colored(
            ui,
            format!("Текущий лимит: {}", logic::charge_text(&self.state)),
            theme::MUTED,
        );
        ui.add_space(6.0);
        theme::control_card(ui, |ui| {
            theme::section(ui, "Готовые режимы");
            ui.horizontal_wrapped(|ui| {
                for preset in logic::CHARGE_PRESETS {
                    if theme::choice(ui, preset.caption, active == Some(&preset)).clicked() {
                        self.command(Command::new(
                            format!("Лимит зарядки: {}.", preset.caption),
                            &["charge", preset.name],
                        ));
                    }
                }
            });
            theme::note(
                ui,
                "Full — перед поездкой. Lifespan — если ноутбук часто подключён к розетке.",
            );
        });
        theme::control_card(ui, |ui| self.custom_charge_controls(ui));
    }

    fn custom_charge_controls(&mut self, ui: &mut Ui) {
        theme::section(ui, "Свой диапазон");
        ui.horizontal(|ui| {
            theme::label(ui, "от");
            if theme::number(ui, &mut self.charge_min, 20..=99, " %").changed() {
                self.charge_edited = true;
            }
            theme::label(ui, "до");
            if theme::number(ui, &mut self.charge_max, 21..=100, " %").changed() {
                self.charge_edited = true;
            }
            if theme::choice(ui, "Применить диапазон", false).clicked() {
                let range = logic::ChargeRange {
                    min: self.charge_min,
                    max: self.charge_max,
                };
                match range.validate() {
                    Ok(range) => {
                        self.charge_edited = false;
                        self.command(Command::new(
                            format!("Лимит зарядки: {}–{} %.", range.min, range.max),
                            &[
                                "charge",
                                "--min",
                                &range.min.to_string(),
                                "--max",
                                &range.max.to_string(),
                            ],
                        ));
                    }
                    Err(error) => self.say(format!("Неверный диапазон: {error}."), Tone::Bad),
                }
            }
        });
        theme::note(
            ui,
            "Для долговечности батареи лучше держать заряд в пределах 40–80 %. Зелёным выделен диапазон, \
             который активен сейчас.\nПолностью зарядить перед поездкой: Full, затем верните привычный диапазон.",
        );
    }

    // ----- page: fans -----

    fn fans_page(&mut self, ui: &mut Ui) {
        theme::title(ui, "Вентиляторы");
        let cpu = self.state.fan_cpu;
        let gpu = self.state.fan_gpu;
        theme::label_colored(
            ui,
            "Авто — штатный режим. Максимум и турбо требуют подтверждения.",
            theme::MUTED,
        );
        ui.columns_const(|[processor, graphics]| {
            theme::control_card(processor, |ui| {
                theme::section(ui, "Процессор");
                theme::label(ui, logic::value(self.state.cpu_rpm, "об/мин"));
                ui.horizontal_wrapped(|ui| {
                    self.pick(
                        ui,
                        "Авто",
                        cpu == FanMode::Auto,
                        "Вентилятор ЦП: автоматика.",
                        &["fan", "cpu", "auto"],
                    );
                    self.ask(
                        ui,
                        "Максимум",
                        cpu == FanMode::Full,
                        "Вентилятор ЦП будет всегда крутиться на полную. Включить?",
                        "Вентилятор ЦП: максимум.",
                        &["fan", "cpu", "full"],
                    );
                    self.ask(
                        ui,
                        "Турбо",
                        cpu == FanMode::Turbo,
                        TURBO_QUESTION,
                        "Вентилятор ЦП: турбо.",
                        &["fan", "cpu", "turbo"],
                    );
                });
            });
            theme::control_card(graphics, |ui| {
                theme::section(ui, "Видеокарта");
                theme::label(ui, logic::value(self.state.gpu_rpm, "об/мин"));
                ui.horizontal_wrapped(|ui| {
                    self.pick(
                        ui,
                        "Авто",
                        gpu == FanMode::Auto,
                        "Вентилятор ГП: автоматика.",
                        &["fan", "gpu", "auto"],
                    );
                    self.ask(
                        ui,
                        "Максимум",
                        gpu == FanMode::Full,
                        "Вентилятор ГП будет всегда крутиться на полную. Включить?",
                        "Вентилятор ГП: максимум.",
                        &["fan", "gpu", "full"],
                    );
                    self.ask(
                        ui,
                        "Турбо",
                        gpu == FanMode::Turbo,
                        TURBO_QUESTION,
                        "Вентилятор ГП: турбо.",
                        &["fan", "gpu", "turbo"],
                    );
                });
            });
        });
        theme::section(ui, "Оба вентилятора");
        ui.horizontal_wrapped(|ui| {
            self.pick(
                ui,
                "Оба: авто",
                cpu == FanMode::Auto && gpu == FanMode::Auto,
                "Оба вентилятора: автоматика.",
                &["fan", "both", "auto"],
            );
            self.ask(
                ui,
                "Оба: максимум",
                cpu == FanMode::Full && gpu == FanMode::Full,
                "Оба вентилятора будут постоянно работать на полной скорости. Включить?",
                "Оба вентилятора: максимум.",
                &["fan", "both", "full"],
            );
            self.ask(
                ui,
                "Оба: турбо",
                cpu == FanMode::Turbo && gpu == FanMode::Turbo,
                TURBO_QUESTION,
                "Оба вентилятора: турбо.",
                &["fan", "both", "turbo"],
            );
        });
        theme::section(ui, "Постоянная скорость (ШИМ)");
        ui.horizontal(|ui| {
            theme::combo(ui, "fan-target", self.fan_target.caption(), |ui| {
                ui.selectable_value(&mut self.fan_target, FanTarget::Cpu, "ЦП");
                ui.selectable_value(&mut self.fan_target, FanTarget::Gpu, "ГП");
                ui.selectable_value(&mut self.fan_target, FanTarget::Both, "оба");
            });
            theme::number(ui, &mut self.fan_speed, 0..=255, "");
            theme::label(ui, "из 255");
            if theme::choice(ui, "Применить скорость", false).clicked() {
                let (target, speed) = (self.fan_target, self.fan_speed);
                self.command(
                    Command::new(
                        format!("Вентиляторы ({}): постоянная скорость {speed} из 255.", target.caption()),
                        &["fan", target.word(), "custom", &speed.to_string()],
                    )
                    .confirm(format!(
                        "При фиксированной скорости контроллер перестаёт повышать обороты при нагреве. Применить {speed} из 255?"
                    )),
                );
            }
        });
        theme::note(
            ui,
            "Зелёным выделены активные режимы. «Авто» возвращает управление контроллеру — это обычный режим ноутбука.\n\
             «Турбо» помечен разработчиками контроллера как небезопасный режим.",
        );
    }

    // ----- page: lights -----

    fn lights_page(&mut self, ui: &mut Ui) {
        theme::title(ui, "Подсветка");
        ui.horizontal(|ui| {
            if theme::tab(ui, "Клавиатура и кольцо", !self.show_sleep_lighting).clicked()
            {
                self.show_sleep_lighting = false;
            }
            if theme::tab(ui, "Кольцо во сне", self.show_sleep_lighting).clicked() {
                self.show_sleep_lighting = true;
            }
        });
        if self.show_sleep_lighting {
            self.sleep_ring_controls(ui);
        } else {
            self.lighting_controls(ui);
        }
    }

    fn lighting_controls(&mut self, ui: &mut Ui) {
        let keyboard = self.state.keyboard;
        theme::section(ui, "Клавиатура");
        ui.horizontal(|ui| {
            self.pick(
                ui,
                "Выкл",
                keyboard == KeyboardLight::Off,
                "Подсветка клавиатуры выключена.",
                &["kbd", "off"],
            );
            self.pick(
                ui,
                "Слабая",
                keyboard == KeyboardLight::Low,
                "Подсветка клавиатуры: слабая.",
                &["kbd", "low"],
            );
            self.pick(
                ui,
                "Средняя",
                keyboard == KeyboardLight::Medium,
                "Подсветка клавиатуры: средняя.",
                &["kbd", "medium"],
            );
            self.pick(
                ui,
                "Яркая",
                keyboard == KeyboardLight::High,
                "Подсветка клавиатуры: яркая.",
                &["kbd", "high"],
            );
        });
        ui.horizontal(|ui| {
            theme::label(ui, "Своя яркость");
            theme::number(ui, &mut self.keyboard_level, 0..=255, "");
            theme::label(ui, "из 255");
            if theme::choice(ui, "Применить", false).clicked() {
                let level = self.keyboard_level;
                self.command(Command::new(
                    format!("Подсветка клавиатуры: уровень {level} из 255."),
                    &["kbd", "custom", &level.to_string()],
                ));
            }
        });
        let ring = self.state.ring.clone();
        theme::section(ui, "Кольцо");
        ui.horizontal(|ui| {
            theme::label_colored(ui, logic::ring_text(&ring), theme::GOOD);
            self.pick(
                ui,
                "Авто",
                ring == RingMode::Auto,
                "Кольцо: автоматика контроллера.",
                &["led", "auto"],
            );
            self.pick(
                ui,
                "Выкл",
                ring == RingMode::Off,
                "Кольцо выключено.",
                &["led", "custom", "0"],
            );
        });
        ui.horizontal(|ui| {
            theme::label(ui, "Яркость кольца");
            theme::number(ui, &mut self.ring_level, 0..=255, " / 255");
            if theme::choice(ui, "Применить к кольцу", false).clicked() {
                let level = self.ring_level.to_string();
                self.command(Command::new(
                    "Яркость кольца применена.",
                    &["led", "custom", &level],
                ));
            }
        });
        theme::section(ui, "Дыхание");
        ui.horizontal(|ui| {
            theme::combo(ui, "breath", preset_caption(self.breath), |ui| {
                for breath in &BREATHS {
                    ui.selectable_value(&mut self.breath, breath.name, preset_caption(breath.name));
                }
            });
            if theme::choice(ui, "Включить дыхание", false).clicked() {
                let name = self.breath;
                self.command(Command::new(
                    format!("Кольцо: дыхание «{name}» ({} %).", logic::brightness(name)),
                    &["led", "breath", name],
                ));
            }
        });
        theme::section(ui, "Одна вспышка");
        ui.horizontal(|ui| {
            theme::combo(ui, "flash", self.flash, |ui| {
                for breath in &BREATHS {
                    ui.selectable_value(&mut self.flash, breath.name, breath.name);
                }
            });
            theme::number(ui, &mut self.flash_seconds, 1..=10, " сек");
            if theme::choice(ui, "Мигнуть", false).clicked() {
                let (name, seconds) = (self.flash, self.flash_seconds);
                self.command(
                    Command::new(
                        format!("Вспышка «{name}» на {seconds} с."),
                        &["led", "flash", name, "--for", &seconds.to_string()],
                    )
                    .without_refresh(),
                );
            }
        });
        theme::note(
            ui,
            "При смене питания наблюдатель вернёт правило с вкладки «Кольцо и зарядка».",
        );
    }

    fn sleep_ring_controls(&mut self, ui: &mut Ui) {
        let current = &self.state.ring_sleep;
        let automatic = *current == RingMode::Auto;
        let off = *current == RingMode::Off;
        theme::label(ui, format!("Во сне: {}", logic::ring_text(current)));
        theme::note(
            ui,
            "Это настройка сна ноутбука, а не пресет дыхания «sleep» или правило зарядки.",
        );
        ui.horizontal_wrapped(|ui| {
            self.pick(
                ui,
                "Во сне: авто",
                automatic,
                "Кольцо во сне: авто.",
                &["led", "sleep", "auto"],
            );
            self.pick(
                ui,
                "Во сне: выкл",
                off,
                "Кольцо во сне: выключено.",
                &["led", "sleep", "custom", "0"],
            );
            theme::number(ui, &mut self.sleep_level, 0..=255, " / 255");
            if theme::choice(ui, "Применить яркость сна", false).clicked() {
                let level = self.sleep_level.to_string();
                self.command(Command::new(
                    "Яркость кольца во сне применена.",
                    &["led", "sleep", "custom", &level],
                ));
            }
        });
        ui.horizontal_wrapped(|ui| {
            theme::combo(
                ui,
                "sleep-breath",
                preset_caption(self.sleep_breath),
                |ui| {
                    for breath in &BREATHS {
                        ui.selectable_value(
                            &mut self.sleep_breath,
                            breath.name,
                            preset_caption(breath.name),
                        );
                    }
                },
            );
            if theme::choice(ui, "Применить дыхание во сне", false).clicked() {
                self.command(Command::new(
                    "Дыхание кольца во сне применено.",
                    &["led", "sleep", "breath", self.sleep_breath],
                ));
            }
        });
    }

    // ----- page: ring and charger -----

    fn ring_page(&mut self, ui: &mut Ui) {
        theme::title(ui, "Кольцо и зарядка");
        theme::note(ui, &logic::ring_rule_text());

        let (running, busy) = (self.watcher_running, self.busy);
        ui.horizontal(|ui| {
            let state = if running {
                "работает"
            } else {
                "остановлен"
            };
            theme::label_colored(
                ui,
                format!("Наблюдатель: {state}"),
                if running { theme::GOOD } else { theme::WARN },
            );
            theme::label(
                ui,
                format!("сейчас {}", power::source_text(PowerSource::now())),
            );
        });
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!running && !busy, |ui| {
                if theme::sized_choice(ui, "Включить наблюдателя", 216.0, false).clicked()
                {
                    self.start_watcher();
                }
            });
            ui.add_enabled_ui(running && !busy, |ui| {
                if theme::sized_choice(ui, "Выключить наблюдателя", 216.0, false).clicked()
                {
                    self.stop_watcher();
                }
            });
            ui.add_enabled_ui(!busy, |ui| {
                if theme::sized_choice(ui, "Применить сейчас", 204.0, false).clicked()
                {
                    self.sync_ring();
                }
            });
        });
        let autostart = self
            .task_state
            .map_or("не прочитан", tasks::TaskState::text);
        theme::label(ui, format!("Запускать при входе в Windows: {autostart}"));
        ui.horizontal(|ui| {
            if theme::choice(ui, "Включить", false).clicked() {
                self.install_task();
            }
            if theme::choice(ui, "Выключить", false).clicked() {
                self.remove_task();
            }
        });
        theme::label(ui, "Журнал наблюдателя");
        let height = (ui.available_height() - 4.0).max(OUTPUT_LINE * 4.0);
        let mut journal = std::mem::take(&mut self.journal);
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                theme::output_box(ui, &mut journal, (height / OUTPUT_LINE) as usize);
            },
        );
        self.journal = journal;
    }

    // ----- page: service -----

    fn service_page(&mut self, ui: &mut Ui) {
        theme::title(ui, "Служба Lecoo");
        theme::control_card(ui, |ui| self.service_diagnostics(ui));
        theme::control_card(ui, |ui| self.alarm_controls(ui));
    }

    fn service_diagnostics(&mut self, ui: &mut Ui) {
        theme::section(ui, "Диагностика контроллера");
        ui.horizontal_wrapped(|ui| {
            if theme::choice(ui, "Настройки службы", false).clicked() {
                self.read_settings();
            }
            if theme::choice(ui, "О контроллере", false).clicked() {
                self.read_controller();
            }
            if theme::choice(ui, "Отключить телеметрию", false).clicked() {
                self.command(
                    Command::new("Телеметрия отключена.", &["daemon", "telemetry", "disable"])
                        .confirm("Отключить отправку анонимной телеметрии разработчикам Lecoo Control Center?"),
                );
            }
            if theme::choice(ui, "Проверка железа…", false).clicked() {
                self.act(Action::HardwareTest);
            }
        });
        if self.service_output.is_empty() {
            theme::note(
                ui,
                "Нажмите «О контроллере» или «Настройки службы», чтобы показать сведения.",
            );
        } else {
            theme::output_box(ui, &mut self.service_output, SERVICE_ROWS);
        }
    }

    fn alarm_controls(&mut self, ui: &mut Ui) {
        theme::section(ui, "Предупреждение о перегреве");
        theme::label_colored(ui, logic::alarm_text(self.state.alarm), theme::MUTED);
        let alarm = self.state.alarm;
        ui.horizontal(|ui| {
            self.pick(
                ui,
                "Включить (95 °C)",
                alarm == OverheatAlarm::At(95),
                "Тревога перегрева включена, порог 95 °C.",
                &["daemon", "overheat", "on"],
            );
            self.pick(
                ui,
                "Отключить",
                alarm == OverheatAlarm::Off,
                "Тревога перегрева отключена.",
                &["daemon", "overheat", "off"],
            );
        });
        ui.horizontal(|ui| {
            theme::label(ui, "Свой порог");
            theme::number(ui, &mut self.alarm_threshold, 80..=100, " °C");
            if theme::choice(ui, "Применить порог", false).clicked() {
                let threshold = self.alarm_threshold;
                if self.state.alarm.degrees() == Some(threshold) {
                    self.say("Этот порог уже установлен.", Tone::Neutral);
                } else {
                    self.command(
                        Command::new(format!("Порог тревоги: {threshold} °C."), &["daemon", "overheat", &threshold.to_string()])
                            .confirm(format!("Тревога перегрева будет срабатывать, когда процессор нагреется до {threshold} °C. Применить?")),
                    );
                }
            }
        });
        theme::note(
            ui,
            "При перегреве кольцо мигает даже на батарее. После остывания служба возвращает прежний режим подсветки.",
        );
    }

    // ----- the two text outputs of the service page -----

    /// Shows the daemon's saved settings in the output box.
    fn read_settings(&mut self) {
        self.read_output(
            &["daemon", "settings", "read"],
            "Настройки службы прочитаны.",
        );
    }

    /// Shows what the controller is. "daemon version" prints the same lines as "info",
    /// so it is only the fallback.
    fn read_controller(&mut self) {
        if self.only_record(Recorded::Read(vec!["info".to_owned()])) {
            return;
        }
        self.busy = true;
        self.say("Выполняется: info …", Tone::Neutral);
        self.spawn(|| {
            let info = cli::run(&["info"], snapshot::TIMEOUT);
            let attempt = if cli::failure_reason(&info).is_none() {
                info
            } else {
                cli::run(&["daemon", "version"], snapshot::TIMEOUT)
            };
            Msg::Output {
                text: shown_text(&attempt),
                footer: output_footer(&attempt, "Сведения о контроллере получены."),
            }
        });
    }

    /// Reads a text from the client and shows it in the output box.
    fn read_output(&mut self, args: &[&str], ok_text: &str) {
        if self.only_record(Recorded::Read(
            args.iter().map(|argument| (*argument).to_owned()).collect(),
        )) {
            return;
        }
        self.busy = true;
        self.say(
            format!("Выполняется: {} …", cli::display_args(args)),
            Tone::Neutral,
        );
        let args: Vec<String> = args.iter().map(|argument| (*argument).to_owned()).collect();
        let ok_text = ok_text.to_owned();
        self.spawn(move || {
            let attempt = cli::run(
                &args.iter().map(String::as_str).collect::<Vec<_>>(),
                snapshot::TIMEOUT,
            );
            Msg::Output {
                text: shown_text(&attempt),
                footer: output_footer(&attempt, &ok_text),
            }
        });
    }
}

/// What the output box shows for a finished reading.
fn shown_text(attempt: &cli::Attempt) -> String {
    match attempt {
        Ok(output) => output.stdout.trim().replace("\r\n", "\n"),
        Err(error) => format!("Не получено ({error})"),
    }
}

/// What the status line says about a finished reading.
fn output_footer(attempt: &cli::Attempt, ok_text: &str) -> Footer {
    if cli::failure_reason(attempt).is_none() {
        Footer::new(ok_text, Tone::Good)
    } else {
        Footer::new("Служба не ответила.", Tone::Bad)
    }
}

fn status_tile(ui: &mut Ui, title: &str, value: &str, subtitle: &str) {
    Frame::new()
        .fill(theme::INPUT)
        .corner_radius(8)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            theme::label_colored(ui, title, theme::MUTED);
            ui.label(theme::bold(value).size(23.0).color(theme::TEXT));
            theme::label_colored(ui, subtitle, theme::MUTED);
        });
}

fn details(ui: &mut Ui, rows: &[(&str, String)]) {
    let width = ui.available_width();
    let label_width = width * 0.39;
    for (name, value) in rows {
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(label_width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(label_width);
                    theme::label_colored(ui, *name, theme::MUTED);
                },
            );
            theme::value(ui, value);
        });
    }
}

/// "sleep  (25 %)".
fn preset_caption(name: &str) -> String {
    format!("{name}  ({} %)", logic::brightness(name))
}
