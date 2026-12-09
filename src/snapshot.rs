//! Reads the laptop's whole state from the client with one-shot commands.

use std::time::Duration;

use crate::{cli, state::DeviceState};

/// How long each reading command may take.
pub const TIMEOUT: Duration = Duration::from_secs(4);

/// Everything the one-shot commands report.
#[derive(Debug)]
pub struct Snapshot {
    pub state: DeviceState,
    /// How the attempt to read the daemon's saved settings went.
    pub settings: cli::Attempt,
}

impl Snapshot {
    /// True when the daemon's saved settings were read.
    pub fn settings_read(&self) -> bool {
        cli::failure_reason(&self.settings).is_none()
    }

    /// How long the settings text is, or 0 when it was not read.
    pub fn settings_length(&self) -> usize {
        self.settings
            .as_ref()
            .map_or(0, |output| output.stdout.chars().count())
    }
}

/// Runs a reading command and feeds its text to `apply`.
fn read_into(state: &mut DeviceState, args: &[&str], apply: fn(&mut DeviceState, &str)) {
    if let Ok(output) = cli::run(args, TIMEOUT) {
        apply(state, &output.stdout);
    }
}

/// The state as the client reports it right now. Temperatures and fan speeds come from the
/// `temps` and `fans` commands; the live stream of the window replaces them once a second.
pub fn read() -> Snapshot {
    let mut snapshot = Snapshot {
        state: DeviceState::default(),
        settings: Err(cli::RunError::Spawn("настройки не читались".to_owned())),
    };
    let power = cli::run(&["power"], TIMEOUT);
    snapshot.state.reachable = cli::failure_reason(&power).is_none();
    if let Ok(output) = &power {
        snapshot.state.apply_power(&output.stdout);
        read_into(&mut snapshot.state, &["charge"], DeviceState::apply_charge);
        read_into(
            &mut snapshot.state,
            &["battery"],
            DeviceState::apply_battery,
        );
        read_into(
            &mut snapshot.state,
            &["daemon", "overheat"],
            DeviceState::apply_alarm_text,
        );
        read_into(&mut snapshot.state, &["temps"], DeviceState::apply_temps);
        read_into(&mut snapshot.state, &["fans"], DeviceState::apply_fans);
        read_into(
            &mut snapshot.state,
            &["info"],
            DeviceState::apply_service_version,
        );
        snapshot.settings = cli::run(&["daemon", "settings", "read"], TIMEOUT);
        if let Ok(output) = &snapshot.settings {
            snapshot.state.apply_settings(&output.stdout);
        }
    }
    snapshot
}
