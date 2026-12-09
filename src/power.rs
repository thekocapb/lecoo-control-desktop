//! Where the laptop takes its power from, straight from Windows.

use std::mem;

use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// The source the laptop currently runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerSource {
    /// The charger is connected.
    Ac,
    /// The battery.
    Battery,
}

impl PowerSource {
    /// Reads the current source; `None` when Windows cannot tell.
    pub fn now() -> Option<Self> {
        // SAFETY: SYSTEM_POWER_STATUS is a plain struct of integers, so all-zero bytes are a valid value.
        let mut status: SYSTEM_POWER_STATUS = unsafe { mem::zeroed() };
        // SAFETY: passes a pointer to writable memory of the size the function expects.
        if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
            return None;
        }
        match status.ACLineStatus {
            1 => Some(Self::Ac),
            0 => Some(Self::Battery),
            _ => None,
        }
    }
}

/// "от сети" / "от батареи", or "питание неизвестно" when Windows cannot tell.
pub fn source_text(source: Option<PowerSource>) -> &'static str {
    match source {
        Some(PowerSource::Ac) => "от сети",
        Some(PowerSource::Battery) => "от батареи",
        None => "питание неизвестно",
    }
}
