//! Pure helpers shared by the window, the diagnostics and the tests: texts, presets and validation.

use std::fmt;

use crate::state::{DeviceState, FanMode, KeyboardLight, OverheatAlarm, RingMode, breath_by_name};
use crate::watcher;

/// A charge limit the daemon knows by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChargePreset {
    /// The client's name of the preset.
    pub name: &'static str,
    pub caption: &'static str,
    /// The limits the preset sets; `None` means "no limit".
    pub range: Option<(i32, i32)>,
}

/// The charge presets, as the client prints them.
pub const CHARGE_PRESETS: [ChargePreset; 5] = [
    ChargePreset {
        name: "full",
        caption: "Full — до 100 %",
        range: None,
    },
    ChargePreset {
        name: "high",
        caption: "High — 90–95 %",
        range: Some((90, 95)),
    },
    ChargePreset {
        name: "balanced",
        caption: "Balanced — 70–80 %",
        range: Some((70, 80)),
    },
    ChargePreset {
        name: "lifespan",
        caption: "Lifespan — 55–60 %",
        range: Some((55, 60)),
    },
    ChargePreset {
        name: "desk",
        caption: "Desk — 40–50 %",
        range: Some((40, 50)),
    },
];

/// The preset that matches the limits active now, if there is one.
pub fn active_charge_preset(state: &DeviceState) -> Option<&'static ChargePreset> {
    CHARGE_PRESETS.iter().find(|preset| match preset.range {
        None => state.charge_full,
        Some((min, max)) => {
            !state.charge_full && state.charge_min == Some(min) && state.charge_max == Some(max)
        }
    })
}

/// A charge limit chosen by the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChargeRange {
    pub min: i32,
    pub max: i32,
}

impl ChargeRange {
    /// The lowest limit the client accepts.
    pub const MIN: i32 = 20;
    /// The highest limit the client accepts.
    pub const MAX: i32 = 100;

    /// Checks that the daemon would accept the range.
    pub fn validate(self) -> Result<Self, RangeError> {
        if self.min < Self::MIN {
            return Err(RangeError::MinTooLow);
        }
        if self.max > Self::MAX {
            return Err(RangeError::MaxTooHigh);
        }
        if self.min >= self.max {
            return Err(RangeError::MinNotBelowMax);
        }
        Ok(self)
    }
}

/// Why a charge limit is not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeError {
    MinTooLow,
    MaxTooHigh,
    MinNotBelowMax,
}

impl fmt::Display for RangeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MinTooLow => "минимум — не меньше 20 %",
            Self::MaxTooHigh => "максимум — не больше 100 %",
            Self::MinNotBelowMax => "минимум должен быть меньше максимума",
        })
    }
}

impl std::error::Error for RangeError {}

/// A reading with its unit, or "?" when it is not known.
pub fn value(reading: Option<i32>, unit: &str) -> String {
    match reading {
        Some(number) if unit.is_empty() => number.to_string(),
        Some(number) => format!("{number} {unit}"),
        None => "?".to_owned(),
    }
}

/// A text reading, or "?" when it is not known.
pub fn text(reading: Option<&str>) -> String {
    reading.unwrap_or("?").to_owned()
}

/// The keyboard backlight in words.
pub fn keyboard_text(light: KeyboardLight) -> &'static str {
    match light {
        KeyboardLight::Unknown => "?",
        KeyboardLight::Off => "выключена",
        KeyboardLight::Low => "слабая",
        KeyboardLight::Medium => "средняя",
        KeyboardLight::High => "яркая",
        KeyboardLight::Custom => "своя яркость",
    }
}

/// Whether the daemon sends telemetry, in words.
pub fn telemetry_text(on: Option<bool>) -> &'static str {
    match on {
        Some(true) => "вкл",
        Some(false) => "выкл",
        None => "?",
    }
}

/// The charge limit as shown in the header: "55–60 %" or "без лимита (до 100 %)".
pub fn charge_text(state: &DeviceState) -> String {
    if state.charge_full {
        return "без лимита (до 100 %)".to_owned();
    }
    match (state.charge_min, state.charge_max) {
        (Some(min), Some(max)) if max > 0 => format!("{min}–{max} %"),
        _ => "?".to_owned(),
    }
}

/// Brightness in percent of the breathing preset with this name; 0 for a name that is no preset.
pub fn brightness(preset: &str) -> u8 {
    breath_by_name(preset).map_or(0, |breath| breath.brightness)
}

/// What the ring is doing, in words.
pub fn ring_text(ring: &RingMode) -> String {
    match ring {
        RingMode::Unknown => "неизвестно".to_owned(),
        RingMode::Auto => "автоматика контроллера".to_owned(),
        RingMode::Off => "выключено".to_owned(),
        RingMode::Custom(level) => format!("постоянно, {level} / 255"),
        RingMode::Breath(Some(preset)) => {
            let percent = breath_by_name(preset).map_or(0, |breath| breath.brightness);
            format!("дыхание «{preset}», {percent} %")
        }
        RingMode::Breath(None) => "дыхание".to_owned(),
    }
}

/// The live line of the header: temperatures and fan speeds.
pub fn live_text(state: &DeviceState) -> String {
    format!(
        "ЦП {}     система {}     кулеры {} / {}",
        value(state.cpu_temp, "°C"),
        value(state.system_temp, "°C"),
        value(state.cpu_rpm, ""),
        value(state.gpu_rpm, "об/мин")
    )
}

/// A fan mode in words.
pub fn fan_word(mode: FanMode) -> &'static str {
    match mode {
        FanMode::Unknown => "?",
        FanMode::Auto => "авто",
        FanMode::Full => "максимум",
        FanMode::Turbo => "турбо",
        FanMode::Custom => "своя скорость",
    }
}

/// "ЦП 2501  ·  ГП 2652 об/мин (авто)". Both modes share one bracket when they match,
/// so the line fits its column.
pub fn fans_text(state: &DeviceState) -> String {
    let modes = if state.fan_cpu == state.fan_gpu {
        fan_word(state.fan_cpu).to_owned()
    } else {
        format!(
            "ЦП {}, ГП {}",
            fan_word(state.fan_cpu),
            fan_word(state.fan_gpu)
        )
    };
    format!(
        "ЦП {}  ·  ГП {} ({modes})",
        value(state.cpu_rpm, ""),
        value(state.gpu_rpm, "об/мин")
    )
}

/// The overheat alarm in words.
pub fn alarm_text(alarm: OverheatAlarm) -> String {
    match alarm {
        OverheatAlarm::Unknown => "неизвестно".to_owned(),
        OverheatAlarm::Off => "выключена".to_owned(),
        OverheatAlarm::At(degrees) => format!("включена, порог {degrees} °C"),
    }
}

/// The rule the watcher follows, as one text for the window.
pub fn ring_rule_text() -> String {
    format!(
        "От сети — тихое медленное дыхание «{}» (25 %). От батареи — кольцо выключено. Без вспышек и переходов.",
        watcher::RESTING_EFFECT
    )
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "a panic is the wanted way for a test to fail"
)]
mod tests {
    use super::*;

    fn state_with_charge(full: bool, min: Option<i32>, max: Option<i32>) -> DeviceState {
        DeviceState {
            charge_full: full,
            charge_min: min,
            charge_max: max,
            ..DeviceState::default()
        }
    }

    #[test]
    fn charge_presets_are_recognised_by_their_limits() {
        assert_eq!(
            active_charge_preset(&state_with_charge(true, None, None)).map(|p| p.name),
            Some("full")
        );
        assert_eq!(
            active_charge_preset(&state_with_charge(false, Some(55), Some(60))).map(|p| p.name),
            Some("lifespan")
        );
        assert_eq!(
            active_charge_preset(&state_with_charge(false, Some(40), Some(50))).map(|p| p.name),
            Some("desk")
        );
        assert_eq!(
            active_charge_preset(&state_with_charge(false, Some(50), Some(60))).map(|p| p.name),
            None
        );
        assert_eq!(
            active_charge_preset(&DeviceState::default()).map(|p| p.name),
            None
        );
        for preset in CHARGE_PRESETS {
            let (min, max) = preset.range.unzip();
            assert_eq!(
                active_charge_preset(&state_with_charge(preset.range.is_none(), min, max))
                    .map(|p| p.name),
                Some(preset.name)
            );
        }
    }

    #[test]
    fn charge_text_names_the_limits() {
        assert_eq!(
            charge_text(&state_with_charge(true, None, None)),
            "без лимита (до 100 %)"
        );
        assert_eq!(
            charge_text(&state_with_charge(false, Some(55), Some(60))),
            "55–60 %"
        );
        assert_eq!(charge_text(&DeviceState::default()), "?");
    }

    #[test]
    fn ring_text_covers_every_mode() {
        assert_eq!(ring_text(&RingMode::Unknown), "неизвестно");
        assert_eq!(ring_text(&RingMode::Auto), "автоматика контроллера");
        assert_eq!(ring_text(&RingMode::Off), "выключено");
        assert_eq!(ring_text(&RingMode::Custom(120)), "постоянно, 120 / 255");
        assert_eq!(
            ring_text(&RingMode::Breath(Some("sleep"))),
            "дыхание «sleep», 25 %"
        );
        assert_eq!(ring_text(&RingMode::Breath(None)), "дыхание");
    }

    #[test]
    fn fans_text_brackets_both_modes() {
        let mut state = DeviceState {
            cpu_rpm: Some(2501),
            gpu_rpm: Some(2652),
            ..DeviceState::default()
        };
        state.fan_cpu = FanMode::Auto;
        state.fan_gpu = FanMode::Auto;
        assert_eq!(fans_text(&state), "ЦП 2501  ·  ГП 2652 об/мин (авто)");
        state.fan_gpu = FanMode::Turbo;
        assert_eq!(
            fans_text(&state),
            "ЦП 2501  ·  ГП 2652 об/мин (ЦП авто, ГП турбо)"
        );
        assert_eq!(fans_text(&DeviceState::default()), "ЦП ?  ·  ГП ? (?)");
    }

    #[test]
    fn words_for_keyboard_and_telemetry() {
        assert_eq!(keyboard_text(KeyboardLight::Low), "слабая");
        assert_eq!(keyboard_text(KeyboardLight::Custom), "своя яркость");
        assert_eq!(keyboard_text(KeyboardLight::Unknown), "?");
        assert_eq!(telemetry_text(Some(false)), "выкл");
        assert_eq!(telemetry_text(None), "?");
        assert_eq!(text(Some("100.0 %")), "100.0 %");
        assert_eq!(text(None), "?");
    }

    #[test]
    fn live_text_and_readings() {
        assert_eq!(value(None, "°C"), "?");
        assert_eq!(value(Some(42), "°C"), "42 °C");
        assert_eq!(value(Some(2300), ""), "2300");
        assert_eq!(
            live_text(&DeviceState {
                cpu_temp: Some(42),
                system_temp: Some(36),
                cpu_rpm: Some(2300),
                gpu_rpm: Some(2500),
                ..DeviceState::default()
            }),
            "ЦП 42 °C     система 36 °C     кулеры 2300 / 2500 об/мин"
        );
        assert_eq!(alarm_text(OverheatAlarm::At(95)), "включена, порог 95 °C");
        assert_eq!(alarm_text(OverheatAlarm::Off), "выключена");
    }

    #[test]
    fn charge_range_validation() {
        assert_eq!(
            ChargeRange { min: 55, max: 60 }.validate(),
            Ok(ChargeRange { min: 55, max: 60 })
        );
        assert_eq!(
            ChargeRange { min: 60, max: 55 }.validate().unwrap_err(),
            RangeError::MinNotBelowMax
        );
        assert_eq!(
            ChargeRange { min: 55, max: 55 }.validate().unwrap_err(),
            RangeError::MinNotBelowMax
        );
        assert_eq!(
            ChargeRange { min: 10, max: 80 }.validate().unwrap_err(),
            RangeError::MinTooLow
        );
        assert_eq!(
            ChargeRange { min: 55, max: 101 }.validate().unwrap_err(),
            RangeError::MaxTooHigh
        );
        assert_eq!(
            RangeError::MinTooLow.to_string(),
            "минимум — не меньше 20 %"
        );
        assert!(std::error::Error::source(&RangeError::MaxTooHigh).is_none());
    }

    #[test]
    fn ring_rule_describes_both_power_sources() {
        let text = ring_rule_text();
        for part in ["«sleep»", "От сети", "От батареи", "кольцо выключено"]
        {
            assert!(text.contains(part), "{text} lacks {part}");
        }
    }
}
