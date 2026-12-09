//! `--diagnose`: reads the real client and prints exactly what the window would show.
//! Changes nothing.

use std::fs;
use std::path::Path;

use anyhow::Context;

use crate::{logic, power::PowerSource, snapshot, state::OverheatAlarm, tasks};

/// The report as text: one `name=value` line per reading.
pub fn report() -> String {
    let snapshot = snapshot::read();
    let state = &snapshot.state;
    let mut text = String::new();

    text.push_str(&format!("power: ok={}\n", state.reachable));
    text.push_str(&format!(
        "settingsRead: ok={} length={}\n",
        snapshot.settings_read(),
        snapshot.settings_length()
    ));

    let ac = match PowerSource::now() {
        Some(PowerSource::Ac) => "True",
        Some(PowerSource::Battery) => "False",
        None => "None",
    };
    text.push_str(&format!("ac={ac}\n"));
    text.push_str(&format!(
        "profile={}\n",
        state.profile.as_deref().unwrap_or("?")
    ));
    text.push_str(&format!(
        "charge={}  preset={}\n",
        logic::charge_text(state),
        logic::active_charge_preset(state).map_or("none", |preset| preset.name)
    ));
    text.push_str(&format!(
        "batteryPct={}  state={}\n",
        logic::value(state.battery_pct, "%"),
        state.battery_state.as_deref().unwrap_or("?")
    ));
    text.push_str(&format!(
        "health={}  cycles={}\n",
        state.battery_health.as_deref().unwrap_or("?"),
        state
            .battery_cycles
            .map_or_else(|| "?".to_owned(), |cycles| cycles.to_string())
    ));
    text.push_str(&format!(
        "cpu={}  sys={}  cpuRpm={}  gpuRpm={}\n",
        logic::value(state.cpu_temp, ""),
        logic::value(state.system_temp, ""),
        logic::value(state.cpu_rpm, ""),
        logic::value(state.gpu_rpm, "")
    ));
    text.push_str(&format!("kbd={}\n", state.keyboard.code()));
    text.push_str(&format!(
        "led={}  ->  {}\n",
        state.ring.code(),
        logic::ring_text(&state.ring)
    ));
    let alarm = match state.alarm {
        OverheatAlarm::At(degrees) => degrees.to_string(),
        OverheatAlarm::Off => "off".to_owned(),
        OverheatAlarm::Unknown => "?".to_owned(),
    };
    text.push_str(&format!("overheat={alarm}\n"));
    let telemetry = match state.telemetry {
        Some(true) => "вкл",
        Some(false) => "выкл",
        None => "?",
    };
    text.push_str(&format!("telemetry={telemetry}\n"));
    text.push_str(&format!(
        "fanCpu={}  fanGpu={}\n",
        state.fan_cpu.code(),
        state.fan_gpu.code()
    ));
    text.push_str(&format!(
        "serviceVersion={}\n",
        state.service_version.as_deref().unwrap_or("?")
    ));
    text.push_str(&format!("watcherRunning={}\n", tasks::watcher_running()));
    text.push_str(&format!("task={}\n", tasks::task_state().text()));
    text
}

/// Writes the report to `out_path` when one is given, and always prints it.
pub fn run(out_path: Option<&Path>) -> anyhow::Result<()> {
    let report = report();
    if let Some(path) = out_path {
        fs::write(path, &report)
            .with_context(|| format!("не удалось записать файл {}", path.display()))?;
    }
    println!("{report}");
    Ok(())
}
