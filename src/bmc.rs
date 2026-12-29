//! High-level BMC operations: fan speed control and sensor collection.

use crate::error::{DecfanError, Result};
use crate::ipmi::IpmiClient;
use crate::preset::{Preset, validate_percent};
use crate::sdr::{self, SensorReading};

const NETFN_DELL_OEM: u8 = 0x30;
const CMD_DELL_FAN_CONTROL: u8 = 0x30;

const FAN_CMD_DISABLE_AUTO: [u8; 2] = [0x01, 0x00];
const FAN_CMD_ENABLE_AUTO: [u8; 2] = [0x01, 0x01];
const FAN_SET_ALL: u8 = 0xff;

/// Validate a percentage and convert it to `u8`.
///
/// # Errors
/// Returns [`DecfanError::InvalidInput`] if `percent` is outside `10..=100`.
pub fn checked_percent(percent: i64) -> Result<u8> {
    validate_percent(percent).map_err(|value| {
        DecfanError::InvalidInput(format!(
            "fan speed {value}% is out of range (allowed: 10-100)"
        ))
    })
}

/// Validate a zero-based fan index (0..=5).
///
/// # Errors
/// Returns [`DecfanError::InvalidInput`] if `fan` is outside `0..=5`.
pub fn checked_fan_index(fan: i64) -> Result<u8> {
    if (0..=5).contains(&fan) {
        u8::try_from(fan).map_err(|_| DecfanError::InvalidInput(format!("invalid fan index {fan}")))
    } else {
        Err(DecfanError::InvalidInput(format!(
            "fan index {fan} is out of range (allowed: 0-5, corresponding to Fan_1..Fan_6)"
        )))
    }
}

fn disable_auto_mode(session: &mut crate::ipmi::IpmiSession) -> Result<()> {
    session.command_ok(NETFN_DELL_OEM, CMD_DELL_FAN_CONTROL, &FAN_CMD_DISABLE_AUTO)?;
    Ok(())
}

fn set_all_in_session(session: &mut crate::ipmi::IpmiSession, percent: u8) -> Result<()> {
    disable_auto_mode(session)?;
    session.command_ok(
        NETFN_DELL_OEM,
        CMD_DELL_FAN_CONTROL,
        &[0x02, FAN_SET_ALL, percent],
    )?;
    Ok(())
}

fn set_one_in_session(
    session: &mut crate::ipmi::IpmiSession,
    fan_index: u8,
    percent: u8,
) -> Result<()> {
    disable_auto_mode(session)?;
    session.command_ok(
        NETFN_DELL_OEM,
        CMD_DELL_FAN_CONTROL,
        &[0x02, fan_index, percent],
    )?;
    Ok(())
}

/// Set all six fans to the same speed (0xff command, matching "Set Fans Speed").
///
/// # Errors
/// Returns an error if the speed is out of range, the BMC is unreachable, or
/// the BMC rejects a command.
pub fn set_all_fans(client: &IpmiClient, percent: i64) -> Result<u8> {
    let percent = checked_percent(percent)?;
    let mut session = client.session()?;
    set_all_in_session(&mut session, percent)?;
    Ok(percent)
}

/// Set a single fan (zero-based index 0..=5) to the given speed.
///
/// # Errors
/// Returns an error if the fan index or speed is out of range, the BMC is
/// unreachable, or the BMC rejects a command.
pub fn set_single_fan(client: &IpmiClient, fan: i64, percent: i64) -> Result<(u8, u8)> {
    let percent = checked_percent(percent)?;
    let fan = checked_fan_index(fan)?;
    let mut session = client.session()?;
    set_one_in_session(&mut session, fan, percent)?;
    Ok((fan, percent))
}

/// Restore automatic fan control on the BMC.
///
/// # Errors
/// Returns an error if the BMC is unreachable or rejects the command.
pub fn reset_fans_to_auto(client: &IpmiClient) -> Result<()> {
    let mut session = client.session()?;
    session.command_ok(NETFN_DELL_OEM, CMD_DELL_FAN_CONTROL, &FAN_CMD_ENABLE_AUTO)?;
    Ok(())
}

/// Apply a preset exactly like the original application: for each fan, first
/// disable automatic mode and then send the per-fan speed command.
///
/// # Errors
/// Returns [`DecfanError::InvalidInput`] if any preset speed is out of range,
/// or an IPMI error if the BMC is unreachable or rejects a command.
pub fn apply_preset(client: &IpmiClient, preset: &Preset) -> Result<()> {
    for speed in preset.speeds {
        validate_percent(i64::from(speed))
            .map_err(|value| DecfanError::InvalidInput(format!("invalid preset speed {value}")))?;
    }
    let mut session = client.session()?;
    for (index, speed) in preset.speeds.iter().copied().enumerate() {
        #[allow(clippy::cast_possible_truncation)]
        let fan_index = index as u8;
        set_one_in_session(&mut session, fan_index, speed)?;
    }
    Ok(())
}

/// Read the filtered sensor table from the BMC.
///
/// # Errors
/// Returns an error if the BMC is unreachable, rejects a command, or reports
/// no SDR records.
pub fn fetch_sensors(client: &IpmiClient) -> Result<Vec<SensorReading>> {
    let mut session = client.session()?;
    sdr::read_sensors(&mut session)
}

/// Test helper that restores automatic fan control when dropped, even if a
/// write test fails or panics. Not used by production commands because manual
/// fan settings are meant to persist after `decfan set`.
#[derive(Debug)]
pub struct AutoModeGuard {
    client: IpmiClient,
}

impl AutoModeGuard {
    /// Arm the guard. From this point on, dropping it attempts `reset_fans_to_auto`.
    #[must_use]
    pub fn new(client: IpmiClient) -> Self {
        Self { client }
    }
}

impl Drop for AutoModeGuard {
    fn drop(&mut self) {
        let _ = reset_fans_to_auto(&self.client);
    }
}
