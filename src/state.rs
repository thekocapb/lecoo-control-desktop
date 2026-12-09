//! Everything the window shows about the laptop, read from the text the client prints.
//!
//! The client (`lecoo-ctrl`) is the only way this program talks to the hardware, and it prints
//! human-readable Russian text, so every reading here is a pattern applied to that text.

use std::sync::LazyLock;

use regex::Regex;

/// How the controller drives a fan, as the client spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FanMode {
    #[default]
    Unknown,
    Auto,
    Full,
    Turbo,
    Custom,
}

impl FanMode {
    fn from_word(word: &str) -> Self {
        match word {
            "auto" => Self::Auto,
            "full" => Self::Full,
            "turbo" => Self::Turbo,
            "custom" => Self::Custom,
            _ => Self::Unknown,
        }
    }

    /// The client's spelling: `auto`, `full`, `turbo`, `custom` or `?`.
    pub fn code(self) -> &'static str {
        match self {
            Self::Unknown => "?",
            Self::Auto => "auto",
            Self::Full => "full",
            Self::Turbo => "turbo",
            Self::Custom => "custom",
        }
    }
}

/// Keyboard backlight level, as the client spells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyboardLight {
    #[default]
    Unknown,
    Off,
    Low,
    Medium,
    High,
    Custom,
}

impl KeyboardLight {
    fn from_word(word: &str) -> Self {
        match word {
            "off" => Self::Off,
            "low" => Self::Low,
            "medium" => Self::Medium,
            "high" => Self::High,
            "custom" => Self::Custom,
            _ => Self::Unknown,
        }
    }

    /// The client's spelling: `off`, `low`, `medium`, `high`, `custom` or `?`.
    pub fn code(self) -> &'static str {
        match self {
            Self::Unknown => "?",
            Self::Off => "off",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Custom => "custom",
        }
    }
}

/// What the light ring is doing (the daemon's `led_mode` setting).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RingMode {
    #[default]
    Unknown,
    /// The controller decides by itself.
    Auto,
    Off,
    /// Steady brightness, 1–255.
    Custom(u8),
    /// Breathing with a named preset, or with parameters that match no preset.
    Breath(Option<&'static str>),
}

impl RingMode {
    /// Short spelling for the diagnostics file: `auto`, `off`, `custom 120`, a preset name or `?`.
    pub fn code(&self) -> String {
        match self {
            Self::Unknown => "?".to_owned(),
            Self::Auto => "auto".to_owned(),
            Self::Off => "off".to_owned(),
            Self::Custom(level) => format!("custom {level}"),
            Self::Breath(Some(preset)) => (*preset).to_owned(),
            Self::Breath(None) => "дыхание".to_owned(),
        }
    }
}

/// The daemon's overheat alarm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverheatAlarm {
    #[default]
    Unknown,
    Off,
    /// Raised when the processor reaches this temperature in °C.
    At(i32),
}

impl OverheatAlarm {
    /// The temperature the alarm is set to, when it is on.
    pub fn degrees(self) -> Option<i32> {
        match self {
            Self::At(degrees) => Some(degrees),
            Self::Unknown | Self::Off => None,
        }
    }
}

/// One named breathing preset of the ring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Breath {
    pub name: &'static str,
    /// Brightness of the preset in percent.
    pub brightness: u8,
    /// How the daemon's settings name the preset:
    /// brightness | step up | step down | pause at the top | pause at the bottom.
    /// Taken from the daemon's `led.rs`, v0.6.0.
    pub settings_key: &'static str,
}

/// All breathing presets, dimmest first.
pub const BREATHS: [Breath; 11] = [
    Breath {
        name: "sleep",
        brightness: 25,
        settings_key: "Max25Percent|Slow|Slow|Sec0_5|Sec1",
    },
    Breath {
        name: "sonar",
        brightness: 25,
        settings_key: "Max25Percent|Fast|Slow|Sec0_5|Sec2",
    },
    Breath {
        name: "zen",
        brightness: 50,
        settings_key: "Max50Percent|Slow|Slow|Sec1|Sec1",
    },
    Breath {
        name: "toxic",
        brightness: 50,
        settings_key: "Max50Percent|Fast|Slow|Ms250|Sec1",
    },
    Breath {
        name: "smooth",
        brightness: 75,
        settings_key: "Max75Percent|Medium|Medium|Ms250|Ms250",
    },
    Breath {
        name: "vacuum",
        brightness: 75,
        settings_key: "Max75Percent|Slow|Instant|Sec1|Ms250",
    },
    Breath {
        name: "alert",
        brightness: 75,
        settings_key: "Max75Percent|Instant|Instant|Ms125|Ms125",
    },
    Breath {
        name: "ping",
        brightness: 100,
        settings_key: "Max100Percent|Instant|Slow|Ms15|Sec0_5",
    },
    Breath {
        name: "energetic",
        brightness: 100,
        settings_key: "Max100Percent|Fast|Medium|Ms125|Ms125",
    },
    Breath {
        name: "warning",
        brightness: 100,
        settings_key: "Max100Percent|Fast|Fast|Ms15|Ms15",
    },
    Breath {
        name: "panic",
        brightness: 100,
        settings_key: "Max100Percent|Instant|Instant|Ms15|Ms15",
    },
];

/// The breathing preset with this name.
pub fn breath_by_name(name: &str) -> Option<&'static Breath> {
    BREATHS.iter().find(|breath| breath.name == name)
}

/// The breathing preset the daemon's settings describe with this key.
pub fn breath_by_settings_key(key: &str) -> Option<&'static Breath> {
    BREATHS.iter().find(|breath| breath.settings_key == key)
}

/// Patterns for the text the client prints.
struct Patterns {
    /// One line of the live "monitoring" stream.
    live: Regex,
    profile: Regex,
    charge_target: Regex,
    charge_full: Regex,
    charge_range: Regex,
    battery_pct: Regex,
    battery_state: Regex,
    battery_health: Regex,
    battery_cycles: Regex,
    battery_voltage: Regex,
    battery_energy: Regex,
    battery_power: Regex,
    battery_remaining: Regex,
    battery_capacity: Regex,
    alarm_text: Regex,
    alarm_text_off: Regex,
    setting_power: Regex,
    setting_telemetry: Regex,
    setting_alarm: Regex,
    setting_keyboard: Regex,
    setting_fan_cpu: Regex,
    setting_fan_gpu: Regex,
    setting_charge: Regex,
    ring_custom: Regex,
    ring_breath: Regex,
    cpu_temp: Regex,
    system_temp: Regex,
    cpu_rpm: Regex,
    gpu_rpm: Regex,
    service_version: Regex,
}

static P: LazyLock<Patterns> = LazyLock::new(|| {
    let pattern = |text: &str| Regex::new(text).expect("fixed pattern");
    Patterns {
        live: pattern(
            r"ЦП:\s*(\d+)\s*°C,\s*Сис:\s*(\d+)\s*°C.*?Кулеры:\s*(\d+)\s*об/мин\s*\(ЦП\),\s*(\d+)\s*об/мин\s*\(ГП\)",
        ),
        profile: pattern(r"Активен:\s*(\S+)"),
        charge_target: pattern(r"Целевое:\s*(.+)"),
        // "Полная емкость" is how the client words an unlimited charge (v0.6.0).
        charge_full: pattern(r"Целевое:\s*Полная"),
        charge_range: pattern(r"(\d+)\s*%\s*\.\.\s*(\d+)\s*%"),
        battery_pct: pattern(r"Батарея:\s*(\d+)\s*%"),
        battery_state: pattern(r"Состояние:\s*(.+)"),
        battery_health: pattern(r"Здоровье:\s*([\d,.]+)\s*%"),
        battery_cycles: pattern(r"Циклы:\s*(\d+)"),
        battery_voltage: pattern(r"Напряжение:\s*(.+)"),
        battery_energy: pattern(r"Энергия:[ \t]*(.+)"),
        battery_power: pattern(r"Мощность:[ \t]*(.+)"),
        battery_remaining: pattern(r"Осталось:[ \t]*(.+)"),
        battery_capacity: pattern(r"(?m)^\s*Заряд:[ \t]*([^\r\n(]+)\(([\d.,]+)\s*%\)"),
        alarm_text: pattern(r"порог\s*(\d+)"),
        alarm_text_off: pattern(r"выключен"),
        setting_power: pattern(r"power_profile:\s*(\w+)"),
        setting_telemetry: pattern(r"telemetry_enabled:\s*(true|false)"),
        setting_alarm: pattern(r"overheat_alert_c:\s*(None|Some\(\s*(\d+)\s*,?\s*\))"),
        setting_keyboard: pattern(r"keyboard_backlight:\s*(\w+)"),
        setting_fan_cpu: pattern(r"fan_mode_cpu:\s*(\w+)"),
        setting_fan_gpu: pattern(r"fan_mode_gpu:\s*(\w+)"),
        setting_charge: pattern(
            r"charge:\s*(Full\b|Preserve\(\s*None|Preserve\(\s*Some\(\s*ChargeRange\s*\{\s*min:\s*(\d+),\s*max:\s*(\d+)|Freeze)",
        ),
        ring_custom: pattern(r"Custom\(\s*(\d+)"),
        ring_breath: pattern(
            r"BreathConfig\s*\{\s*max_brightness:\s*(\w+),\s*step_up:\s*(\w+),\s*step_down:\s*(\w+),\s*delay_at_max:\s*(\w+),\s*delay_at_min:\s*(\w+)",
        ),
        cpu_temp: pattern(r"ЦП:\s*(\d+)\s*°C"),
        system_temp: pattern(r"Система:\s*(\d+)\s*°C"),
        cpu_rpm: pattern(r"ЦП:\s*(\d+)\s*об/мин"),
        gpu_rpm: pattern(r"ГП:\s*(\d+)\s*об/мин"),
        service_version: pattern(r"Версия службы:\s*(.+)"),
    }
});

/// The first capture of the first match, trimmed; `None` when there is no match.
fn capture<'text>(pattern: &Regex, text: &'text str) -> Option<&'text str> {
    pattern
        .captures(text)
        .and_then(|captures| captures.get(1))
        .map(|found| found.as_str().trim())
}

fn number(text: &str) -> Option<i32> {
    text.parse().ok()
}

/// Everything the window shows about the laptop. `None` fields mean "not read (yet)".
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeviceState {
    /// False until the service answered for the first time.
    pub reachable: bool,
    /// `Silent`, `Default` or `Performance`.
    pub profile: Option<String>,
    /// True when the charge is not limited.
    pub charge_full: bool,
    pub charge_min: Option<i32>,
    pub charge_max: Option<i32>,
    pub battery_pct: Option<i32>,
    pub battery_state: Option<String>,
    /// For example "100.0 %".
    pub battery_health: Option<String>,
    pub battery_cycles: Option<u32>,
    pub battery_voltage: Option<String>,
    pub battery_energy: Option<String>,
    /// Signed power and current as reported by the controller.
    pub battery_power: Option<String>,
    /// Estimated time remaining, when the controller provides it.
    pub battery_remaining: Option<String>,
    /// Current and full capacity in mAh.
    pub battery_capacity: Option<String>,
    /// Configured behavior of the rear light while the laptop sleeps.
    pub ring_sleep: RingMode,
    pub cpu_temp: Option<i32>,
    pub system_temp: Option<i32>,
    pub cpu_rpm: Option<i32>,
    pub gpu_rpm: Option<i32>,
    pub fan_cpu: FanMode,
    pub fan_gpu: FanMode,
    pub keyboard: KeyboardLight,
    pub ring: RingMode,
    pub alarm: OverheatAlarm,
    /// True when the daemon sends anonymous telemetry.
    pub telemetry: Option<bool>,
    pub service_version: Option<String>,
}

impl DeviceState {
    /// One line of "lecoo-ctrl monitoring": temperatures and fan speeds, pushed once a second.
    pub fn apply_live(&mut self, line: &str) -> bool {
        let Some(found) = P.live.captures(line) else {
            return false;
        };
        let value = |index: usize| number(found.get(index).map_or("", |m| m.as_str()));
        self.cpu_temp = value(1);
        self.system_temp = value(2);
        self.cpu_rpm = value(3);
        self.gpu_rpm = value(4);
        true
    }

    /// "lecoo-ctrl temps", the fallback when the live stream is unavailable.
    pub fn apply_temps(&mut self, text: &str) {
        if let Some(found) = capture(&P.cpu_temp, text).and_then(number) {
            self.cpu_temp = Some(found);
        }
        if let Some(found) = capture(&P.system_temp, text).and_then(number) {
            self.system_temp = Some(found);
        }
    }

    /// "lecoo-ctrl fans", the fallback when the live stream is unavailable.
    pub fn apply_fans(&mut self, text: &str) {
        if let Some(found) = capture(&P.cpu_rpm, text).and_then(number) {
            self.cpu_rpm = Some(found);
        }
        if let Some(found) = capture(&P.gpu_rpm, text).and_then(number) {
            self.gpu_rpm = Some(found);
        }
    }

    /// "lecoo-ctrl power": the profile the controller actually runs.
    pub fn apply_power(&mut self, text: &str) {
        if let Some(word) = capture(&P.profile, text) {
            let mut letters = word.chars();
            self.profile = Some(match letters.next() {
                Some(first) => {
                    first.to_uppercase().collect::<String>() + &letters.as_str().to_lowercase()
                }
                None => String::new(),
            });
        }
    }

    /// "lecoo-ctrl charge": the target limits and the battery percentage.
    pub fn apply_charge(&mut self, text: &str) {
        // Only the "target" line counts; the "real" line reports the same range and must not override it.
        if let Some(found) = P.charge_target.captures(text) {
            let text_of = |index: usize| found.get(index).map_or("", |m| m.as_str());
            let line = text_of(0);
            let target = text_of(1).trim();
            if let Some(range) = P.charge_range.captures(target) {
                self.charge_full = false;
                self.charge_min = number(range.get(1).map_or("", |m| m.as_str()));
                self.charge_max = number(range.get(2).map_or("", |m| m.as_str()));
            } else if P.charge_full.is_match(line) {
                self.charge_full = true;
                self.charge_min = None;
                self.charge_max = None;
            }
        }
        if let Some(found) = capture(&P.battery_pct, text).and_then(number) {
            self.battery_pct = Some(found);
        }
    }

    /// "lecoo-ctrl battery".
    pub fn apply_battery(&mut self, text: &str) {
        if let Some(found) = capture(&P.battery_state, text) {
            self.battery_state = Some(found.to_owned());
        }
        if let Some(found) = capture(&P.battery_health, text) {
            self.battery_health = Some(format!("{} %", found.replace(',', ".")));
        }
        if let Some(found) = capture(&P.battery_cycles, text).and_then(|cycles| cycles.parse().ok())
        {
            self.battery_cycles = Some(found);
        }
        if let Some(found) = capture(&P.battery_voltage, text) {
            self.battery_voltage = Some(found.to_owned());
        }
        if let Some(found) = capture(&P.battery_energy, text) {
            self.battery_energy = Some(found.to_owned());
        }
        self.battery_power = capture(&P.battery_power, text).map(str::to_owned);
        self.battery_remaining = capture(&P.battery_remaining, text).map(str::to_owned);
        self.battery_capacity = None;
        if let Some(fields) = P.battery_capacity.captures(text) {
            self.battery_capacity = fields.get(1).map(|field| field.as_str().trim().to_owned());
            if let Some(percent) = fields
                .get(2)
                .and_then(|field| field.as_str().split(['.', ',']).next().and_then(number))
            {
                self.battery_pct = Some(percent);
            }
        }
    }

    /// "lecoo-ctrl daemon overheat" without arguments shows the current alarm.
    pub fn apply_alarm_text(&mut self, text: &str) {
        if P.alarm_text_off.is_match(text) {
            self.alarm = OverheatAlarm::Off;
        } else if let Some(found) = capture(&P.alarm_text, text).and_then(number) {
            self.alarm = OverheatAlarm::At(found);
        }
    }

    /// The version from "lecoo-ctrl info" or "lecoo-ctrl daemon version".
    pub fn apply_service_version(&mut self, text: &str) {
        if let Some(found) = capture(&P.service_version, text) {
            self.service_version = Some(found.to_owned());
        }
    }

    /// "lecoo-ctrl daemon settings read": the settings the daemon saved (free-form debug text).
    pub fn apply_settings(&mut self, text: &str) {
        if self.profile.is_none() {
            self.profile = capture(&P.setting_power, text).map(str::to_owned);
        }
        if let Some(found) = capture(&P.setting_telemetry, text) {
            self.telemetry = Some(found == "true");
        }
        match capture(&P.setting_alarm, text) {
            Some("None") => self.alarm = OverheatAlarm::Off,
            Some(_) => {
                if let Some(found) = P
                    .setting_alarm
                    .captures(text)
                    .and_then(|c| c.get(2))
                    .and_then(|m| number(m.as_str()))
                {
                    self.alarm = OverheatAlarm::At(found);
                }
            }
            None => {}
        }
        if let Some(word) = capture(&P.setting_keyboard, text) {
            self.keyboard = KeyboardLight::from_word(&word.to_lowercase());
        }
        if let Some(word) = capture(&P.setting_fan_cpu, text) {
            self.fan_cpu = FanMode::from_word(&word.to_lowercase());
        }
        if let Some(word) = capture(&P.setting_fan_gpu, text) {
            self.fan_gpu = FanMode::from_word(&word.to_lowercase());
        }
        if let Some(range) = P.setting_charge.captures(text) {
            let kind = range.get(1).map_or("", |m| m.as_str());
            if kind.starts_with("Full") {
                self.charge_full = true;
                self.charge_min = None;
                self.charge_max = None;
            } else if let (Some(min), Some(max)) = (range.get(2), range.get(3)) {
                self.charge_full = false;
                self.charge_min = number(min.as_str());
                self.charge_max = number(max.as_str());
            }
        }
        if let Some(ring) = field_block(text, "led_mode")
            .as_deref()
            .and_then(parse_ring_block)
        {
            self.ring = ring;
        }
        if let Some(ring) = field_block(text, "led_on_sleep")
            .as_deref()
            .and_then(parse_ring_block)
        {
            self.ring_sleep = ring;
        }
    }
}

/// The lines of one field of a Rust debug dump such as the daemon's settings: the line that
/// starts with `    <field>:` and the lines that belong to its value (they are indented deeper
/// or close a bracket).
fn field_block(text: &str, field: &str) -> Option<String> {
    let head = format!("    {field}:");
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.iter().position(|line| line.starts_with(&head))?;
    let end = lines[start + 1..]
        .iter()
        .position(|line| !(line.starts_with("     ") || line.trim_start().starts_with(')')))
        .map_or(lines.len(), |offset| start + 1 + offset);
    Some(lines[start..end].join("\n"))
}

/// What a `led_mode` block says: the first word of its value, then the parameters.
fn parse_ring_block(block: &str) -> Option<RingMode> {
    let (_, value) = block.lines().next()?.split_once(':')?;
    let value = value.trim();
    if value.starts_with("Auto") {
        Some(RingMode::Auto)
    } else if value.starts_with("Custom") {
        let level = capture(&P.ring_custom, block).and_then(|level| level.parse::<u8>().ok())?;
        Some(if level == 0 {
            RingMode::Off
        } else {
            RingMode::Custom(level)
        })
    } else if value.starts_with("Animation") {
        let found = P.ring_breath.captures(block)?;
        let key = (1..=5)
            .map(|index| found.get(index).map_or("", |m| m.as_str()))
            .collect::<Vec<_>>()
            .join("|");
        Some(RingMode::Breath(
            breath_by_settings_key(&key).map(|breath| breath.name),
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = "CurrentSettings {\r\n    telemetry_enabled: false,\r\n    telemetry_client_id: 16415627594898831499,\r\n    keyboard_backlight: Low,\r\n    led_mode: Animation(\r\n        BreathConfig {\r\n            max_brightness: Max25Percent,\r\n            step_up: Slow,\r\n            step_down: Slow,\r\n            delay_at_max: Sec0_5,\r\n            delay_at_min: Sec1,\r\n        },\r\n    ),\r\n    led_on_sleep: Animation(\r\n        BreathConfig {\r\n            max_brightness: Max25Percent,\r\n            step_up: Slow,\r\n            step_down: Slow,\r\n            delay_at_max: Sec0_5,\r\n            delay_at_min: Sec1,\r\n        },\r\n    ),\r\n    overheat_alert_c: Some(\r\n        95,\r\n    ),\r\n    power_profile: Silent,\r\n    charge: Preserve(\r\n        Some(\r\n            ChargeRange {\r\n                min: 55,\r\n                max: 60,\r\n            },\r\n        ),\r\n    ),\r\n    fan_mode_cpu: Auto,\r\n    fan_mode_gpu: Auto,\r\n}\r\n";

    fn settings(body: &str) -> String {
        format!("CurrentSettings {{{body}}}\n")
    }

    #[test]
    fn profile_from_power_command() {
        let mut state = DeviceState::default();
        state.apply_power("⚡ Профиль:\r\n   Активен: Performance\r\n");
        assert_eq!(state.profile.as_deref(), Some("Performance"));
        state.apply_power("Активен: Silent");
        assert_eq!(state.profile.as_deref(), Some("Silent"));
    }

    #[test]
    fn charge_limits_and_percentage() {
        let mut state = DeviceState::default();
        state.apply_charge("   Целевое:   Сбережение (55% .. 60%)\r\n   Батарея:   60%\r\n");
        assert_eq!(
            (
                state.charge_full,
                state.charge_min,
                state.charge_max,
                state.battery_pct
            ),
            (false, Some(55), Some(60), Some(60))
        );

        state.apply_charge("   Целевое:   Полная емкость\r\n   Реальное:  Полная емкость\r\n   Батарея:   100%\r\n");
        assert!(state.charge_full);
        assert_eq!((state.charge_min, state.charge_max), (None, None));

        state.apply_charge("   Целевое:   Настольный режим (40% .. 50%)");
        assert_eq!(
            (state.charge_full, state.charge_min, state.charge_max),
            (false, Some(40), Some(50))
        );

        // Firmware-chosen limits (N161A boards): must not be read as a range.
        state.apply_charge("   Целевое:   Сбережение (Автоматически)\r\n");
        assert_eq!(
            (state.charge_full, state.charge_min, state.charge_max),
            (false, Some(40), Some(50))
        );
    }

    #[test]
    fn live_stream_line() {
        let mut state = DeviceState::default();
        state.apply_live(
            "🌡️ ЦП: 49°C, Сис: 36°C | 💨 Кулеры: 2542 об/мин (ЦП), 2925 об/мин (ГП)\r\n",
        );
        assert_eq!(
            (
                state.cpu_temp,
                state.system_temp,
                state.cpu_rpm,
                state.gpu_rpm
            ),
            (Some(49), Some(36), Some(2542), Some(2925))
        );
        state.apply_live("Monitoring started. Interval: 1000 ms");
        assert_eq!(state.cpu_temp, Some(49));
    }

    #[test]
    fn battery_command() {
        let mut state = DeviceState::default();
        state.apply_battery("Состояние:  От сети\nЗдоровье:   100.0%\nЦиклы:      105\n");
        assert_eq!(state.battery_state.as_deref(), Some("От сети"));
        assert_eq!(state.battery_health.as_deref(), Some("100.0 %"));
        assert_eq!(state.battery_cycles, Some(105));
    }

    #[test]
    fn battery_details_follow_the_report_and_clear_missing_estimates() {
        let mut state = DeviceState::default();
        state.apply_battery("   Мощность: -11.7 Вт (-792 мА)\r\n   Осталось: ~1 ч 42 мин\r\n   Заряд: 1352 / 5200 мА·ч (26,0%)\r\n");
        assert_eq!(state.battery_power.as_deref(), Some("-11.7 Вт (-792 мА)"));
        assert_eq!(state.battery_remaining.as_deref(), Some("~1 ч 42 мин"));
        assert_eq!(state.battery_capacity.as_deref(), Some("1352 / 5200 мА·ч"));
        assert_eq!(state.battery_pct, Some(26));
        state.apply_battery("   Состояние: От сети\r\n   Мощность: 0 Вт\r\n");
        assert_eq!(state.battery_remaining, None);
        assert_eq!(state.battery_capacity, None);
    }

    #[test]
    fn temps_and_fans_commands() {
        let mut state = DeviceState::default();
        state.apply_temps("🌡️ Температуры:\r\n   ЦП: 48 °C\r\n   Система: 36 °C\r\n");
        assert_eq!((state.cpu_temp, state.system_temp), (Some(48), Some(36)));
        state.apply_fans("💨 Кулеры:\r\n   ЦП: 2401 об/мин\r\n   ГП: 2629 об/мин\r\n");
        assert_eq!((state.cpu_rpm, state.gpu_rpm), (Some(2401), Some(2629)));
    }

    #[test]
    fn alarm_command() {
        let mut state = DeviceState::default();
        state.apply_alarm_text("🌡️ Сигнал перегрева: включён, порог 95 °C\r\n");
        assert_eq!(state.alarm, OverheatAlarm::At(95));
        state.apply_alarm_text("🌡️ Сигнал перегрева: выключен\r\n");
        assert_eq!(state.alarm, OverheatAlarm::Off);
    }

    #[test]
    fn full_settings_dump() {
        let mut state = DeviceState::default();
        state.apply_settings(SETTINGS);
        assert_eq!(state.telemetry, Some(false));
        assert_eq!(state.keyboard, KeyboardLight::Low);
        assert_eq!(state.alarm, OverheatAlarm::At(95));
        assert_eq!(state.ring, RingMode::Breath(Some("sleep")));
        assert_eq!((state.charge_min, state.charge_max), (Some(55), Some(60)));
        assert_eq!(
            (state.fan_cpu, state.fan_gpu),
            (FanMode::Auto, FanMode::Auto)
        );
        assert_eq!(state.profile.as_deref(), Some("Silent"));
    }

    #[test]
    fn ring_and_alarm_from_short_settings() {
        let mut state = DeviceState::default();
        state.apply_settings(&settings(
            "\r\n    overheat_alert_c: None,\r\n    led_mode: Custom(\r\n        0,\r\n    ),\r\n",
        ));
        assert_eq!(
            (state.alarm, state.ring.clone()),
            (OverheatAlarm::Off, RingMode::Off)
        );

        state.apply_settings(&settings(
            "\r\n    overheat_alert_c: Some(\r\n        90,\r\n    ),\r\n    led_mode: Auto,\r\n",
        ));
        assert_eq!(
            (state.alarm, state.ring.clone()),
            (OverheatAlarm::At(90), RingMode::Auto)
        );
    }

    #[test]
    fn ring_block_ends_where_led_on_sleep_begins() {
        let mut state = DeviceState::default();
        state.apply_settings(&settings("\r\n    telemetry_enabled: false,\r\n    led_mode: Custom(\r\n        0,\r\n    ),\r\n    led_on_sleep: Animation(\r\n        BreathConfig {\r\n            max_brightness: Max25Percent,\r\n            step_up: Slow,\r\n            step_down: Slow,\r\n            delay_at_max: Sec0_5,\r\n            delay_at_min: Sec1,\r\n        },\r\n    ),\r\n    overheat_alert_c: Some(\r\n        95,\r\n    ),\r\n"));
        assert_eq!(state.ring, RingMode::Off);
        assert_eq!(state.alarm, OverheatAlarm::At(95));

        state.apply_settings(&settings(
            "\r\n    led_mode: Custom(\r\n        120,\r\n    ),\r\n    led_on_sleep: Auto,\r\n",
        ));
        assert_eq!(state.ring, RingMode::Custom(120));
        assert_eq!(state.ring_sleep, RingMode::Auto);

        state.apply_settings(&settings("\r\n    led_mode: Animation(\r\n        BreathConfig {\r\n            max_brightness: Max100Percent,\r\n            step_up: Fast,\r\n            step_down: Medium,\r\n            delay_at_max: Ms125,\r\n            delay_at_min: Ms125,\r\n        },\r\n    ),\r\n    led_on_sleep: Custom(\r\n        0,\r\n    ),\r\n"));
        assert_eq!(state.ring, RingMode::Breath(Some("energetic")));

        state.apply_settings(&settings(
            "\r\n    led_mode: Auto,\r\n    led_on_sleep: Custom(\r\n        0,\r\n    ),\r\n",
        ));
        assert_eq!(state.ring, RingMode::Auto);
    }

    #[test]
    fn field_block_stops_at_the_next_field_or_the_closing_brace() {
        let dump = "CurrentSettings {\n    led_mode: Custom(\n        120,\n    ),\n    led_on_sleep: Custom(\n        0,\n    ),\n    other: Auto,\n}\n";
        assert_eq!(
            field_block(dump, "led_mode").as_deref(),
            Some("    led_mode: Custom(\n        120,\n    ),")
        );
        assert_eq!(
            field_block(dump, "led_on_sleep").as_deref(),
            Some("    led_on_sleep: Custom(\n        0,\n    ),")
        );
        assert_eq!(
            field_block(dump, "other").as_deref(),
            Some("    other: Auto,")
        );
        assert_eq!(field_block(dump, "missing"), None);
        assert_eq!(
            field_block("    led_mode: Auto,\n}\n", "led_mode").as_deref(),
            Some("    led_mode: Auto,")
        );
    }

    #[test]
    fn unknown_breathing_parameters_are_still_breathing() {
        let mut state = DeviceState::default();
        state.apply_settings(&settings("\r\n    led_mode: Animation(\r\n        BreathConfig {\r\n            max_brightness: Max25Percent,\r\n            step_up: Fast,\r\n            step_down: Fast,\r\n            delay_at_max: Sec3,\r\n            delay_at_min: Sec1,\r\n        },\r\n    ),\r\n"));
        assert_eq!(state.ring, RingMode::Breath(None));
    }

    #[test]
    fn service_version() {
        let mut state = DeviceState::default();
        state.apply_service_version(
            "Контроллер: IT5571 (Рев. 07)\nСмещение HRAM: 0x0400\nВерсия службы: 0.6.0\n",
        );
        assert_eq!(state.service_version.as_deref(), Some("0.6.0"));
    }

    #[test]
    fn breath_table() {
        assert_eq!(breath_by_name("sleep").map(|b| b.brightness), Some(25));
        assert_eq!(breath_by_name("zen").map(|b| b.brightness), Some(50));
        assert_eq!(breath_by_name("alert").map(|b| b.brightness), Some(75));
        assert_eq!(breath_by_name("panic").map(|b| b.brightness), Some(100));
        assert_eq!(breath_by_name("nosuch"), None);
        for breath in &BREATHS {
            assert_eq!(
                breath_by_settings_key(breath.settings_key).map(|b| b.name),
                Some(breath.name)
            );
        }
        let keys: Vec<&str> = BREATHS.iter().map(|b| b.settings_key).collect();
        assert_eq!(
            keys.iter().collect::<std::collections::HashSet<_>>().len(),
            BREATHS.len(),
            "keys are unique"
        );
    }
}
