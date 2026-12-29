//! SDR repository traversal, sensor record decoding and sensor readings.
//!
//! This is a focused pure-Rust equivalent of the `ipmitool sensor` data path
//! used by the original application: it reads full and compact sensor records
//! from the SDR repository, converts raw readings/thresholds and keeps only
//! sensors whose names contain `Temp`, `RPM`, `Voltage` or `Current`.

use serde::Serialize;

use crate::error::{DecfanError, Result, completion_code_name};
use crate::ipmi::IpmiSession;

const NETFN_STORAGE: u8 = 0x0a;
const NETFN_SENSOR_EVENT: u8 = 0x04;

const CMD_GET_SDR_REPO_INFO: u8 = 0x20;
const CMD_RESERVE_SDR_REPOSITORY: u8 = 0x22;
const CMD_GET_SDR: u8 = 0x23;
const CMD_GET_SENSOR_READING: u8 = 0x2d;
const CMD_GET_SENSOR_THRESHOLDS: u8 = 0x27;

const RECORD_TYPE_FULL_SENSOR: u8 = 0x01;
const RECORD_TYPE_COMPACT_SENSOR: u8 = 0x02;

const UNIT_DESCRIPTIONS: [&str; 93] = [
    "unspecified",
    "degrees C",
    "degrees F",
    "degrees K",
    "Volts",
    "Amps",
    "Watts",
    "Joules",
    "Coulombs",
    "VA",
    "Nits",
    "lumen",
    "lux",
    "Candela",
    "kPa",
    "PSI",
    "Newton",
    "CFM",
    "RPM",
    "Hz",
    "microsecond",
    "millisecond",
    "second",
    "minute",
    "hour",
    "day",
    "week",
    "mil",
    "inches",
    "feet",
    "cu in",
    "cu feet",
    "mm",
    "cm",
    "m",
    "cu cm",
    "cu m",
    "liters",
    "fluid ounce",
    "radians",
    "steradians",
    "revolutions",
    "cycles",
    "gravities",
    "ounce",
    "pound",
    "ft-lb",
    "oz-in",
    "gauss",
    "gilberts",
    "henry",
    "millihenry",
    "farad",
    "microfarad",
    "ohms",
    "siemens",
    "mole",
    "becquerel",
    "PPM",
    "reserved",
    "Decibels",
    "DbA",
    "DbC",
    "gray",
    "sievert",
    "color temp deg K",
    "bit",
    "kilobit",
    "megabit",
    "gigabit",
    "byte",
    "kilobyte",
    "megabyte",
    "gigabyte",
    "word",
    "dword",
    "qword",
    "line",
    "hit",
    "miss",
    "retry",
    "reset",
    "overflow",
    "underrun",
    "collision",
    "packets",
    "messages",
    "characters",
    "error",
    "correctable error",
    "uncorrectable error",
    "fatal error",
    "grams",
];

/// One row of the sensor table (the eight columns of the original UI).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SensorReading {
    /// Sensor name from the SDR record.
    pub name: String,
    /// Converted reading or `na`.
    pub reading: String,
    /// Unit string or `discrete`.
    pub unit: String,
    /// Threshold status (`ok`, `nc`, `cr`, `nr`, `na`).
    pub status: String,
    /// Lower critical threshold ("Fault lower").
    pub lower_critical: String,
    /// Lower non-critical threshold ("Warning lower").
    pub lower_non_critical: String,
    /// Upper non-critical threshold ("Warning upper").
    pub upper_non_critical: String,
    /// Upper critical threshold ("Fault upper").
    pub upper_critical: String,
}

/// Parsed sensor metadata from a full or compact SDR record.
#[derive(Debug, Clone)]
pub struct SensorDescriptor {
    pub name: String,
    pub sensor_num: u8,
    pub event_type: u8,
    pub full: Option<FullSensor>,
}

/// Analog conversion and unit data from a Full Sensor Record.
#[derive(Debug, Clone)]
pub struct FullSensor {
    analog_format: u8,
    pct: bool,
    relation: u8,
    base_unit: u8,
    modifier_unit: u8,
    linearization: u8,
    m: i32,
    b: i32,
    b_exp: i32,
    r_exp: i32,
}

impl SensorDescriptor {
    /// Whether this is a threshold sensor (event/reading type 0x01).
    #[must_use]
    pub fn is_threshold(&self) -> bool {
        self.event_type == 0x01
    }

    fn has_analog(&self) -> bool {
        let Some(full) = &self.full else {
            return false;
        };
        if full.analog_format == 0x03 {
            return false;
        }
        // Threshold sensors are analog. The extra check mirrors ipmitool's
        // HP workaround for non-threshold sensors carrying analog units.
        self.is_threshold()
            || full.pct
            || full.relation != 0
            || full.base_unit != 0
            || full.modifier_unit != 0
    }

    fn unit_string(&self) -> String {
        let Some(full) = &self.full else {
            return "discrete".to_string();
        };
        if !self.has_analog() {
            return "discrete".to_string();
        }
        let base = UNIT_DESCRIPTIONS
            .get(usize::from(full.base_unit))
            .copied()
            .unwrap_or("invalid");
        let modifier = UNIT_DESCRIPTIONS
            .get(usize::from(full.modifier_unit))
            .copied()
            .unwrap_or("invalid");
        let pct_prefix = if full.pct { "% " } else { "" };
        match full.relation {
            0 if full.base_unit == 0 && full.pct => "percent".to_string(),
            2 => format!("{pct_prefix}{base}*{modifier}"),
            1 => format!("{pct_prefix}{base}/{modifier}"),
            _ => format!("{pct_prefix}{base}"),
        }
    }

    fn convert_reading(&self, raw: u8) -> f64 {
        let Some(full) = &self.full else {
            return f64::from(raw);
        };
        if !self.has_analog() {
            return f64::from(raw);
        }
        let val = match full.analog_format {
            0x00 => f64::from(raw),
            0x01 => {
                // One's complement: sign-magnitude style handling as ipmitool.
                let adjusted = if raw & 0x80 != 0 {
                    raw.wrapping_add(1)
                } else {
                    raw
                };
                f64::from(i8::from_ne_bytes([adjusted]))
            }
            0x02 => f64::from(i8::from_ne_bytes([raw])),
            _ => 0.0,
        };
        let mut result = ((f64::from(full.m) * val) + (f64::from(full.b) * 10f64.powi(full.b_exp)))
            * 10f64.powi(full.r_exp);
        result = match full.linearization {
            0x01 => result.ln(),
            0x02 => result.log10(),
            0x03 => result.log2(),
            0x04 => result.exp(),
            0x05 => 10f64.powf(result),
            0x06 => 2f64.powf(result),
            0x07 => result.recip(),
            0x08 => result * result,
            0x09 => result * result * result,
            0x0a => result.sqrt(),
            0x0b => result.cbrt(),
            _ => result,
        };
        result
    }

    fn format_reading(&self, raw: u8) -> String {
        if self.has_analog() {
            format!("{:.3}", self.convert_reading(raw))
        } else {
            format!("0x{raw:02x}")
        }
    }

    fn format_threshold(&self, raw: u8) -> String {
        if self.has_analog() {
            format!("{:.3}", self.convert_reading(raw))
        } else {
            format!("0x{raw:x}")
        }
    }
}

/// Read the SDR repository and return filtered sensor descriptors.
///
/// # Errors
/// Returns an IPMI error if the BMC is unreachable, rejects a command, or
/// reports an empty/unavailable SDR repository.
pub fn read_sensor_descriptors(session: &mut IpmiSession) -> Result<Vec<SensorDescriptor>> {
    let info = session.command_ok(NETFN_STORAGE, CMD_GET_SDR_REPO_INFO, &[])?;
    if info.len() < 3 {
        return Err(DecfanError::Protocol(
            "Get SDR Repository Info response is too short".to_string(),
        ));
    }
    let record_count = usize::from(u16::from_le_bytes([info[1], info[2]]));
    if record_count == 0 || record_count == 0xffff {
        return Err(DecfanError::Ipmi(
            "BMC reports no SDR records (or SDR repository is updating)".to_string(),
        ));
    }

    let mut reservation = reserve_sdr(session)?;
    let mut next_id = 0u16;
    let mut descriptors = Vec::new();
    let mut visited = 0usize;

    while next_id != 0xffff && visited < record_count + 32 {
        visited += 1;
        let request_id = next_id;
        let header = read_sdr_header(session, &mut reservation, request_id)?;
        let next_record = header.next_id;
        let record_id = request_id;
        let record_type = header.record_type;
        let body_len = usize::from(header.body_len);

        if matches!(
            record_type,
            RECORD_TYPE_FULL_SENSOR | RECORD_TYPE_COMPACT_SENSOR
        ) {
            let body = read_sdr_body(session, &mut reservation, record_id, body_len)?;
            if let Some(descriptor) = parse_sensor_record(record_type, &body)
                && is_wanted_sensor(&descriptor.name, &descriptor.unit_string())
            {
                descriptors.push(descriptor);
            }
        }
        next_id = next_record;
    }
    Ok(descriptors)
}

/// Read current readings and thresholds for the given sensors.
pub fn read_sensor_values(
    session: &mut IpmiSession,
    descriptors: &[SensorDescriptor],
) -> Vec<SensorReading> {
    descriptors
        .iter()
        .map(|descriptor| read_one_sensor(session, descriptor))
        .collect()
}

/// Refresh every wanted sensor in one call: scan SDR then read all values.
///
/// # Errors
/// Returns an error if the SDR repository cannot be read; individual sensor
/// read failures are reported as `"na"` rows instead.
pub fn read_sensors(session: &mut IpmiSession) -> Result<Vec<SensorReading>> {
    let descriptors = read_sensor_descriptors(session)?;
    Ok(read_sensor_values(session, &descriptors))
}

fn is_wanted_sensor(name: &str, unit: &str) -> bool {
    // The original application filters the pipe-delimited `ipmitool sensor`
    // output line, which includes both the sensor name and its unit. Matching
    // the unit keeps fan rows such as `Fan1 | ... | RPM | ...` visible even
    // when the name itself does not contain `RPM`.
    ["Temp", "RPM", "Voltage", "Current"]
        .iter()
        .any(|keyword| name.contains(keyword) || unit.contains(keyword))
}

fn read_one_sensor(session: &mut IpmiSession, descriptor: &SensorDescriptor) -> SensorReading {
    let mut reading = "na".to_string();
    let mut status = "na".to_string();

    match session.command(
        NETFN_SENSOR_EVENT,
        CMD_GET_SENSOR_READING,
        &[descriptor.sensor_num],
    ) {
        Ok(reply) if reply.ccode == 0 && reply.data.len() >= 2 => {
            let raw = reply.data[0];
            let flags = reply.data[1];
            let unavailable = flags & 0x20 != 0;
            let scanning_disabled = flags & 0x40 == 0;
            if !unavailable && !scanning_disabled {
                reading = descriptor.format_reading(raw);
                if descriptor.is_threshold() {
                    status = threshold_status(reply.data.get(2).copied().unwrap_or(0)).to_string();
                } else {
                    status = "ok".to_string();
                }
            }
        }
        _ => {}
    }

    let mut lower_critical = "na".to_string();
    let mut lower_non_critical = "na".to_string();
    let mut upper_non_critical = "na".to_string();
    let mut upper_critical = "na".to_string();

    if descriptor.full.is_some() && descriptor.is_threshold() {
        let thresholds = session.command(
            NETFN_SENSOR_EVENT,
            CMD_GET_SENSOR_THRESHOLDS,
            &[descriptor.sensor_num],
        );
        if let Ok(reply) = thresholds
            && reply.ccode == 0
            && reply.data.len() >= 7
        {
            let readable = reply.data[0];
            // Response layout: [0] readable mask, [1] lnc, [2] lcr, [3] lnr,
            // [4] unc, [5] ucr, [6] unr.
            if readable & 0x02 != 0 {
                lower_critical = descriptor.format_threshold(reply.data[2]);
            }
            if readable & 0x01 != 0 {
                lower_non_critical = descriptor.format_threshold(reply.data[1]);
            }
            if readable & 0x08 != 0 {
                upper_non_critical = descriptor.format_threshold(reply.data[4]);
            }
            if readable & 0x10 != 0 {
                upper_critical = descriptor.format_threshold(reply.data[5]);
            }
        }
    }

    SensorReading {
        name: descriptor.name.clone(),
        reading,
        unit: descriptor.unit_string(),
        status,
        lower_critical,
        lower_non_critical,
        upper_non_critical,
        upper_critical,
    }
}

fn threshold_status(stat: u8) -> &'static str {
    if stat & (1 << 2) != 0 || stat & (1 << 5) != 0 {
        "nr"
    } else if stat & (1 << 1) != 0 || stat & (1 << 4) != 0 {
        "cr"
    } else if stat & (1 << 0) != 0 || stat & (1 << 3) != 0 {
        "nc"
    } else {
        "ok"
    }
}

struct SdrHeader {
    next_id: u16,
    record_type: u8,
    body_len: u8,
}

struct SdrChunk {
    next_id: u16,
    data: Vec<u8>,
    ccode: u8,
}

fn reserve_sdr(session: &mut IpmiSession) -> Result<u16> {
    let data = session.command_ok(NETFN_STORAGE, CMD_RESERVE_SDR_REPOSITORY, &[])?;
    if data.len() < 2 {
        return Err(DecfanError::Protocol(
            "Reserve SDR Repository response is too short".to_string(),
        ));
    }
    Ok(u16::from_le_bytes([data[0], data[1]]))
}

fn get_sdr_chunk(
    session: &mut IpmiSession,
    reservation: u16,
    record_id: u16,
    offset: u8,
    length: u8,
) -> Result<SdrChunk> {
    let mut request = Vec::with_capacity(6);
    request.extend_from_slice(&reservation.to_le_bytes());
    request.extend_from_slice(&record_id.to_le_bytes());
    request.push(offset);
    request.push(length);
    let reply = session.command(NETFN_STORAGE, CMD_GET_SDR, &request)?;
    let (next_id, data) = if reply.data.len() >= 2 {
        (
            u16::from_le_bytes([reply.data[0], reply.data[1]]),
            if reply.data.len() > 2 {
                reply.data[2..].to_vec()
            } else {
                Vec::new()
            },
        )
    } else {
        (0xffff, Vec::new())
    };
    Ok(SdrChunk {
        next_id,
        data,
        ccode: reply.ccode,
    })
}

fn read_sdr_header(
    session: &mut IpmiSession,
    reservation: &mut u16,
    record_id: u16,
) -> Result<SdrHeader> {
    for _ in 0..6 {
        let chunk = get_sdr_chunk(session, *reservation, record_id, 0, 5)?;
        match chunk.ccode {
            0x00 => {
                if chunk.data.len() < 5 {
                    return Err(DecfanError::Protocol(format!(
                        "Get SDR header for record 0x{record_id:04x} returned too few bytes"
                    )));
                }
                // Record bytes returned: record id (2), version (1), type (1),
                // length (1). The next record id comes from the response prefix.
                return Ok(SdrHeader {
                    next_id: chunk.next_id,
                    record_type: chunk.data[3],
                    body_len: chunk.data[4],
                });
            }
            0xc5 => {
                *reservation = reserve_sdr(session)?;
            }
            other => {
                return Err(DecfanError::Completion {
                    command: CMD_GET_SDR,
                    code: other,
                    name: completion_code_name(other),
                });
            }
        }
    }
    Err(DecfanError::Ipmi(
        "Get SDR header failed repeatedly after renewing the reservation".to_string(),
    ))
}

fn read_sdr_body(
    session: &mut IpmiSession,
    reservation: &mut u16,
    record_id: u16,
    body_len: usize,
) -> Result<Vec<u8>> {
    let mut body = Vec::with_capacity(body_len);
    let mut chunk_size = 32usize;
    let mut reservation_retries = 0usize;

    while body.len() < body_len {
        let remaining = body_len - body.len();
        let request_len = remaining.min(chunk_size);
        let offset = u8::try_from(5 + body.len())
            .map_err(|_| DecfanError::Protocol("SDR record is too large".to_string()))?;
        #[allow(clippy::cast_possible_truncation)]
        let chunk = get_sdr_chunk(session, *reservation, record_id, offset, request_len as u8)?;
        match chunk.ccode {
            0x00 => {
                if chunk.data.is_empty() {
                    return Err(DecfanError::Protocol(format!(
                        "Get SDR body for record 0x{record_id:04x} returned no data"
                    )));
                }
                let take = chunk.data.len().min(request_len);
                body.extend_from_slice(&chunk.data[..take]);
            }
            0xca if chunk_size > 1 => {
                // BMC cannot return that many bytes; shrink the request.
                chunk_size -= 1;
            }
            0xc5 if reservation_retries < 6 => {
                reservation_retries += 1;
                *reservation = reserve_sdr(session)?;
            }
            other => {
                return Err(DecfanError::Completion {
                    command: CMD_GET_SDR,
                    code: other,
                    name: completion_code_name(other),
                });
            }
        }
    }
    Ok(body)
}

fn parse_sensor_record(record_type: u8, body: &[u8]) -> Option<SensorDescriptor> {
    // Both record types share the same 18-byte common header.
    if body.len() < 18 {
        return None;
    }
    let sensor_num = body[2];
    let event_type = body[8];

    let (name, full) = match record_type {
        RECORD_TYPE_FULL_SENSOR => {
            // Only the fixed fields are required; the ID string is variable
            // length and the record ends right after the last name byte.
            if body.len() < 43 {
                return None;
            }
            let name_end = body.len().min(59);
            let name = extract_name(body[42], &body[43..name_end]);
            let unit = body[15];
            let analog_format = (unit >> 6) & 0x03;
            let pct = unit & 0x01 != 0;
            let relation = (unit >> 1) & 0x03;
            let base_unit = body[16];
            let modifier_unit = body[17];
            let linearization = body[18] & 0x7f;
            let mtol = u16::from_le_bytes([body[19], body[20]]);
            let bacc = u32::from_le_bytes([body[21], body[22], body[23], body[24]]);

            // Bit layout matches ipmitool's __TO_M/__TO_B/__TO_*_EXP macros.
            let m_raw = i32::from(mtol & 0x00ff) | (i32::from((mtol >> 6) & 0x0300));
            let m = sign_extend_10(m_raw);
            let b_raw = i32::try_from((bacc & 0x00ff) | ((bacc >> 6) & 0x0300))
                .expect("masked B coefficient fits in i32");
            let b = sign_extend_10(b_raw);
            let b_exp = sign_extend_4(
                i32::try_from((bacc >> 24) & 0x0f).expect("4-bit exponent fits in i32"),
            );
            let r_exp = sign_extend_4(
                i32::try_from((bacc >> 28) & 0x0f).expect("4-bit exponent fits in i32"),
            );

            (
                name,
                Some(FullSensor {
                    analog_format,
                    pct,
                    relation,
                    base_unit,
                    modifier_unit,
                    linearization,
                    m,
                    b,
                    b_exp,
                    r_exp,
                }),
            )
        }
        RECORD_TYPE_COMPACT_SENSOR => {
            // Same as full records: the ID string may end the record early.
            if body.len() < 27 {
                return None;
            }
            let name_end = body.len().min(43);
            (extract_name(body[26], &body[27..name_end]), None)
        }
        _ => return None,
    };
    if name.is_empty() {
        return None;
    }
    Some(SensorDescriptor {
        name,
        sensor_num,
        event_type,
        full,
    })
}

fn extract_name(id_code: u8, raw: &[u8]) -> String {
    let len = usize::from(id_code & 0x1f).min(raw.len());
    String::from_utf8_lossy(&raw[..len])
        .trim_end_matches('\0')
        .trim()
        .to_string()
}

fn sign_extend_10(value: i32) -> i32 {
    if value & 0x0200 != 0 {
        value - 0x0400
    } else {
        value
    }
}

fn sign_extend_4(value: i32) -> i32 {
    if value & 0x08 != 0 {
        value - 0x10
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn full_temp_record(name: &str, m: i16, b: i16, b_exp: i8, r_exp: i8) -> Vec<u8> {
        let mut body = vec![0u8; 59];
        body[2] = 0x01;
        body[8] = 0x01; // threshold
        body[15] = 0x00; // unsigned analog, relation none
        body[16] = 1; // degrees C
        body[18] = 0; // linear
        let m_u16 = u16::from_ne_bytes(m.to_ne_bytes()) & 0x03ff;
        let mut mtol = m_u16 & 0x00ff;
        mtol |= (m_u16 & 0x0300) << 6;
        body[19..21].copy_from_slice(&mtol.to_le_bytes());
        let b_u16 = u16::from_ne_bytes(b.to_ne_bytes()) & 0x03ff;
        let b_exp_byte = u8::from_ne_bytes([b_exp.to_ne_bytes()[0]]);
        let r_exp_byte = u8::from_ne_bytes([r_exp.to_ne_bytes()[0]]);
        let b_u32 = (u32::from(b_u16) & 0x00ff)
            | ((u32::from(b_u16) & 0x0300) << 6)
            | (u32::from(b_exp_byte & 0x0f) << 24)
            | (u32::from(r_exp_byte & 0x0f) << 28);
        body[21..25].copy_from_slice(&b_u32.to_le_bytes());
        body[42] = u8::try_from(name.len()).expect("name fits in u8") | 0xc0;
        body[43..43 + name.len()].copy_from_slice(name.as_bytes());
        body
    }

    #[test]
    fn converts_linear_and_exponent_readings() {
        let body = full_temp_record("Temp", 10, 0, 0, 0);
        let descriptor = parse_sensor_record(RECORD_TYPE_FULL_SENSOR, &body).unwrap();
        assert_eq!(descriptor.name, "Temp");
        assert_eq!(descriptor.unit_string(), "degrees C");
        assert_eq!(descriptor.format_reading(0x2a), "420.000");

        let body = full_temp_record("Temp", 1, 0, 0, -1);
        let descriptor = parse_sensor_record(RECORD_TYPE_FULL_SENSOR, &body).unwrap();
        assert_eq!(descriptor.format_reading(0x2a), "4.200");

        let body = full_temp_record("Temp", 1, -10, 0, 0);
        let descriptor = parse_sensor_record(RECORD_TYPE_FULL_SENSOR, &body).unwrap();
        assert_eq!(descriptor.format_reading(0x32), "40.000");

        let body = full_temp_record("Temp", -1, 100, 0, 0);
        let descriptor = parse_sensor_record(RECORD_TYPE_FULL_SENSOR, &body).unwrap();
        assert_eq!(descriptor.format_reading(0x0a), "90.000");
    }

    #[test]
    fn decodes_signed_analog_formats() {
        let mut body = full_temp_record("Temp", 1, 0, 0, 0);
        body[15] = 0x80; // 2's complement
        let descriptor = parse_sensor_record(RECORD_TYPE_FULL_SENSOR, &body).unwrap();
        assert_eq!(descriptor.format_reading(0xf6), "-10.000");

        body[15] = 0x40; // 1's complement
        let descriptor = parse_sensor_record(RECORD_TYPE_FULL_SENSOR, &body).unwrap();
        assert_eq!(descriptor.format_reading(0xf6), "-9.000");
    }

    #[test]
    fn extracts_compact_name_and_event_type() {
        let mut body = vec![0u8; 43];
        body[2] = 0x22;
        body[8] = 0x6f;
        body[26] = 6;
        body[27..33].copy_from_slice(b"Temp A");
        let descriptor = parse_sensor_record(RECORD_TYPE_COMPACT_SENSOR, &body).unwrap();
        assert_eq!(descriptor.name, "Temp A");
        assert_eq!(descriptor.sensor_num, 0x22);
        assert!(!descriptor.is_threshold());
        assert_eq!(descriptor.unit_string(), "discrete");
    }

    #[test]
    fn accepts_records_truncated_after_the_id_string() {
        // Real iDRAC records end right after the last name byte instead of
        // padding the ID string to 16 bytes.
        let full = full_temp_record("Fan1", 120, 0, 0, 0);
        let full = &full[..47];
        let descriptor = parse_sensor_record(RECORD_TYPE_FULL_SENSOR, full).unwrap();
        assert_eq!(descriptor.name, "Fan1");
        assert_eq!(descriptor.sensor_num, 0x01);
        assert!(descriptor.is_threshold());

        let mut compact = vec![0u8; 30];
        compact[2] = 0x72;
        compact[8] = 0x6f;
        compact[26] = 3;
        compact[27..30].copy_from_slice(b"SEL");
        let descriptor = parse_sensor_record(RECORD_TYPE_COMPACT_SENSOR, &compact).unwrap();
        assert_eq!(descriptor.name, "SEL");
        assert_eq!(descriptor.sensor_num, 0x72);
    }

    #[test]
    fn filters_by_name_or_unit() {
        assert!(is_wanted_sensor("Inlet Temp", "degrees C"));
        assert!(is_wanted_sensor("Fan1", "RPM"));
        assert!(is_wanted_sensor("Voltage 1", "Volts"));
        assert!(is_wanted_sensor("Current 1", "Amps"));
        assert!(!is_wanted_sensor("Fan1", "discrete"));
        assert!(!is_wanted_sensor("Status", "unspecified"));
    }

    #[test]
    fn threshold_status_priority() {
        assert_eq!(threshold_status(0), "ok");
        assert_eq!(threshold_status(1 << 0), "nc");
        assert_eq!(threshold_status((1 << 3) | (1 << 0)), "nc");
        assert_eq!(threshold_status((1 << 4) | (1 << 0)), "cr");
        assert_eq!(threshold_status((1 << 5) | (1 << 4)), "nr");
        assert_eq!(threshold_status((1 << 2) | (1 << 5)), "nr");
    }
}
