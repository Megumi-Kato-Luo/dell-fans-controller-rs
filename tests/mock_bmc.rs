//! End-to-end tests against an in-process mock BMC (RMCP+ server).
//!
//! The mock speaks the same wire protocol as an iDRAC: Open Session, RAKP 1-4
//! for cipher suites 3 and 17, AES-CBC encrypted IPMI messages with integrity
//! trailers, SDR repository reads and sensor readings. It also records every
//! command so tests can assert the exact fan-control sequences.

#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::missing_panics_doc,
    clippy::needless_pass_by_value
)]

use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use decfan::bmc;
use decfan::config::{Overrides, ResolvedConfig, Settings};
use decfan::error::DecfanError;
use decfan::i18n::Lang;
use decfan::ipmi::crypto::{constant_time_eq, decrypt_payload, encrypt_payload, hmac_digest};
use decfan::ipmi::{CipherSuite, IpmiClient};
use decfan::preset::PRESETS;
use tower::ServiceExt;

const RMCP_HEADER: [u8; 4] = [0x06, 0x00, 0xff, 0x07];
const MAX_SDR_CHUNK: u8 = 20;

#[derive(Clone)]
struct MockConfig {
    username: String,
    password: String,
    suite: CipherSuite,
}

impl MockConfig {
    fn new(suite: CipherSuite) -> Self {
        Self {
            username: "root".to_string(),
            password: "calvin".to_string(),
            suite,
        }
    }
}

#[derive(Clone)]
struct CommandRecord {
    netfn: u8,
    cmd: u8,
    data: Vec<u8>,
}

#[derive(Clone)]
struct MockSensor {
    name: String,
    num: u8,
    compact: bool,
    event_type: u8,
    base_unit: u8,
    m: i16,
    b: i16,
    b_exp: i8,
    r_exp: i8,
    raw: u8,
    flags: u8,
    thresh_status: u8,
    thresholds: Option<[u8; 7]>,
}

fn full_sensor(
    name: &str,
    num: u8,
    m: i16,
    r_exp: i8,
    base_unit: u8,
    raw: u8,
    flags: u8,
    thresh_status: u8,
    thresholds: Option<[u8; 7]>,
) -> MockSensor {
    MockSensor {
        name: name.to_string(),
        num,
        compact: false,
        event_type: 0x01,
        base_unit,
        m,
        b: 0,
        b_exp: 0,
        r_exp,
        raw,
        flags,
        thresh_status,
        thresholds,
    }
}

fn default_sensors() -> Vec<MockSensor> {
    vec![
        full_sensor(
            "Temp Inlet",
            0x01,
            1,
            0,
            1, // degrees C
            24,
            0x40,
            0x00,
            Some([0x3f, 10, 5, 0, 80, 90, 95]),
        ),
        full_sensor(
            "RPM Fan1",
            0x02,
            100,
            0,
            18, // RPM
            42,
            0x40,
            0x00,
            Some([0x3f, 20, 15, 10, 45, 50, 55]),
        ),
        full_sensor(
            "Voltage 12V",
            0x03,
            1,
            -1,
            4, // Volts
            120,
            0x40,
            1 << 4, // upper critical
            Some([0x3f, 100, 90, 0, 130, 140, 150]),
        ),
        full_sensor(
            "Current PS1",
            0x04,
            1,
            -1,
            5, // Amps
            25,
            0x40,
            0x00,
            Some([0x3f, 20, 15, 10, 40, 45, 50]),
        ),
        full_sensor(
            "CPU Temp", 0x05, 1, 0, 1, 0, 0x60, // scanning enabled + reading unavailable
            0x00, None,
        ),
        full_sensor(
            "Board Fan1",
            0x06,
            1,
            0,
            18,
            50,
            0x40,
            0x00,
            Some([0x3f, 10, 5, 0, 90, 95, 100]),
        ),
        MockSensor {
            name: "Temp Discrete".to_string(),
            num: 0x07,
            compact: true,
            event_type: 0x6f,
            base_unit: 0,
            m: 1,
            b: 0,
            b_exp: 0,
            r_exp: 0,
            raw: 0,
            flags: 0x40,
            thresh_status: 0,
            thresholds: None,
        },
    ]
}

struct SdrEntry {
    id: u16,
    next_id: u16,
    bytes: Vec<u8>,
}

fn build_full_body(sensor: &MockSensor) -> Vec<u8> {
    let mut body = vec![0u8; 59];
    body[0] = 0x20;
    body[2] = sensor.num;
    body[7] = 0x01;
    body[8] = sensor.event_type;
    body[15] = 0x00; // unsigned, no percentage, no unit modifier
    body[16] = sensor.base_unit;
    body[18] = 0x00; // linear

    let m_bits = (sensor.m as u16) & 0x03ff;
    let mtol = (m_bits & 0x00ff) | ((m_bits & 0x0300) << 6);
    body[19..21].copy_from_slice(&mtol.to_le_bytes());

    let b_bits = (sensor.b as u16) & 0x03ff;
    let bacc = u32::from(b_bits & 0x00ff)
        | (u32::from(b_bits & 0x0300) << 6)
        | (u32::from((sensor.b_exp as u8) & 0x0f) << 24)
        | (u32::from((sensor.r_exp as u8) & 0x0f) << 28);
    body[21..25].copy_from_slice(&bacc.to_le_bytes());

    let name = sensor.name.as_bytes();
    assert!(name.len() <= 16);
    body[42] = (name.len() as u8 & 0x1f) | 0xc0;
    body[43..43 + name.len()].copy_from_slice(name);
    body
}

fn build_compact_body(sensor: &MockSensor) -> Vec<u8> {
    let mut body = vec![0u8; 43];
    body[0] = 0x20;
    body[2] = sensor.num;
    body[7] = 0x01;
    body[8] = sensor.event_type;
    let name = sensor.name.as_bytes();
    assert!(name.len() <= 16);
    body[26] = (name.len() as u8 & 0x1f) | 0xc0;
    body[27..27 + name.len()].copy_from_slice(name);
    body
}

fn build_sdr_records(sensors: &[MockSensor]) -> Vec<SdrEntry> {
    let total = sensors.len();
    sensors
        .iter()
        .enumerate()
        .map(|(index, sensor)| {
            let id = u16::try_from(index + 1).expect("record id");
            let next_id = if index + 1 == total { 0xffff } else { id + 1 };
            let body = if sensor.compact {
                build_compact_body(sensor)
            } else {
                build_full_body(sensor)
            };
            let mut bytes = Vec::with_capacity(5 + body.len());
            bytes.extend_from_slice(&id.to_le_bytes());
            bytes.push(0x51);
            bytes.push(if sensor.compact { 0x02 } else { 0x01 });
            bytes.push(u8::try_from(body.len()).expect("body length"));
            bytes.extend_from_slice(&body);
            SdrEntry { id, next_id, bytes }
        })
        .collect()
}

struct MockShared {
    config: MockConfig,
    sensors: Vec<MockSensor>,
    records: Vec<SdrEntry>,
    reservation: u16,
    next_reservation: u16,
    fan_auto_disabled: bool,
    fan_speeds: [u8; 6],
    commands: Vec<CommandRecord>,
    open_sessions: usize,
    close_sessions: usize,
}

impl MockShared {
    fn new(config: MockConfig, sensors: Vec<MockSensor>) -> Self {
        let records = build_sdr_records(&sensors);
        Self {
            config,
            sensors,
            records,
            reservation: 0,
            next_reservation: 0,
            fan_auto_disabled: false,
            fan_speeds: [0; 6],
            commands: Vec::new(),
            open_sessions: 0,
            close_sessions: 0,
        }
    }

    fn record(&mut self, netfn: u8, cmd: u8, data: &[u8]) {
        self.commands.push(CommandRecord {
            netfn,
            cmd,
            data: data.to_vec(),
        });
    }

    fn sensor(&self, num: u8) -> Option<&MockSensor> {
        self.sensors.iter().find(|sensor| sensor.num == num)
    }
}

/// A running mock BMC. Stops and joins its thread on drop.
struct MockBmc {
    addr: SocketAddr,
    shared: Arc<Mutex<MockShared>>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl MockBmc {
    fn start(config: MockConfig, sensors: Vec<MockSensor>) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("bind mock BMC");
        socket
            .set_read_timeout(Some(Duration::from_millis(20)))
            .expect("read timeout");
        let addr = socket.local_addr().expect("local addr");
        let shared = Arc::new(Mutex::new(MockShared::new(config, sensors)));
        let stop = Arc::new(AtomicBool::new(false));
        let shared_thread = Arc::clone(&shared);
        let stop_thread = Arc::clone(&stop);
        let join = thread::spawn(move || {
            let mut session = MockSession::default();
            let mut buf = [0u8; 2048];
            while !stop_thread.load(Ordering::Relaxed) {
                match socket.recv_from(&mut buf) {
                    Ok((len, src)) => {
                        if let Some(response) =
                            handle_packet(&mut session, &shared_thread, &buf[..len])
                        {
                            let _ = socket.send_to(&response, src);
                        }
                    }
                    Err(err)
                        if matches!(
                            err.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) => {}
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            shared,
            stop,
            join: Some(join),
        }
    }

    fn with_defaults(suite: CipherSuite) -> Self {
        Self::start(MockConfig::new(suite), default_sensors())
    }

    fn port(&self) -> u16 {
        self.addr.port()
    }

    fn client_with_password(&self, password: &str, suite: CipherSuite) -> IpmiClient {
        IpmiClient::new("127.0.0.1", self.addr.port(), "root", password, suite)
            .with_timeout(Duration::from_millis(1200))
            .with_retries(1)
    }

    fn client(&self, suite: CipherSuite) -> IpmiClient {
        self.client_with_password("calvin", suite)
    }

    fn lock(&self) -> MutexGuard<'_, MockShared> {
        self.shared.lock().expect("mock state")
    }

    fn fan_commands(&self) -> Vec<Vec<u8>> {
        self.lock()
            .commands
            .iter()
            .filter(|cmd| cmd.netfn == 0x30 && cmd.cmd == 0x30)
            .map(|cmd| cmd.data.clone())
            .collect()
    }

    fn clear_commands(&self) {
        self.lock().commands.clear();
    }
}

impl Drop for MockBmc {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

#[derive(Default)]
struct MockSession {
    active: bool,
    console_id: u32,
    bmc_id: u32,
    console_rand: [u8; 16],
    bmc_rand: [u8; 16],
    guid: [u8; 16],
    role: u8,
    username: Vec<u8>,
    kuid: Vec<u8>,
    expected_rakp3: Vec<u8>,
    sik: Vec<u8>,
    k1: Vec<u8>,
    k2: Vec<u8>,
}

fn le_u16(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn le_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn checksum(bytes: &[u8]) -> u8 {
    let sum = bytes.iter().fold(0u8, |acc, byte| acc.wrapping_add(*byte));
    (!sum).wrapping_add(1)
}

fn kuid_from_password(password: &str) -> Vec<u8> {
    let mut key = password.as_bytes().to_vec();
    key.truncate(20);
    key.resize(20, 0);
    key
}

fn build_rmcp_plain(payload_type: u8, payload: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(16 + payload.len());
    packet.extend_from_slice(&RMCP_HEADER);
    packet.push(0x06);
    packet.push(payload_type);
    packet.extend_from_slice(&[0u8; 8]); // session id and sequence are zero
    packet.extend_from_slice(
        &u16::try_from(payload.len())
            .expect("payload fits")
            .to_le_bytes(),
    );
    packet.extend_from_slice(payload);
    packet
}

fn build_active_response(
    session: &MockSession,
    suite: CipherSuite,
    seq: u32,
    plain: &[u8],
) -> Vec<u8> {
    let encrypted = encrypt_payload(&session.k2, plain);
    let mut packet = Vec::with_capacity(16 + encrypted.len() + 40);
    packet.extend_from_slice(&RMCP_HEADER);
    packet.push(0x06);
    packet.push(0xc0);
    packet.extend_from_slice(&session.console_id.to_le_bytes());
    packet.extend_from_slice(&seq.to_le_bytes());
    packet.extend_from_slice(
        &u16::try_from(encrypted.len())
            .expect("payload fits")
            .to_le_bytes(),
    );
    packet.extend_from_slice(&encrypted);

    let len_before_auth = 12 + encrypted.len() + 2;
    let pad_len = (4 - (len_before_auth % 4)) % 4;
    packet.resize(packet.len() + pad_len, 0xff);
    packet.push(u8::try_from(pad_len).expect("pad length"));
    packet.push(0x07);
    let mac = hmac_digest(suite, &session.k1, &packet[4..]);
    packet.extend_from_slice(&mac[..suite.authcode_len()]);
    packet
}

fn handle_packet(
    session: &mut MockSession,
    shared: &Arc<Mutex<MockShared>>,
    data: &[u8],
) -> Option<Vec<u8>> {
    if data.len() < 16 || data[..4] != RMCP_HEADER || data[4] != 0x06 {
        return None;
    }
    let payload_type = data[5];
    let base_type = payload_type & 0x3f;
    let session_id = le_u32(&data[6..10]);
    let seq = le_u32(&data[10..14]);
    let payload_len = usize::from(le_u16(&data[14..16]));
    if data.len() < 16 + payload_len {
        return None;
    }
    let payload = &data[16..16 + payload_len];

    match base_type {
        0x10 => Some(handle_open_session(session, shared, payload)),
        0x12 => Some(handle_rakp1(session, shared, payload)),
        0x14 => Some(handle_rakp3(session, shared, payload)),
        0x00 => {
            if !session.active || session_id != session.bmc_id {
                return None;
            }
            handle_active(session, shared, data, seq, payload_len)
        }
        _ => None,
    }
}

fn handle_open_session(
    session: &mut MockSession,
    shared: &Arc<Mutex<MockShared>>,
    payload: &[u8],
) -> Vec<u8> {
    let mut shared = shared.lock().expect("mock state");
    shared.open_sessions += 1;
    let suite = shared.config.suite;
    let console_id = if payload.len() >= 8 {
        le_u32(&payload[4..8])
    } else {
        0
    };
    *session = MockSession {
        active: false,
        console_id,
        bmc_id: 0x1020_3040,
        ..MockSession::default()
    };

    let mut response = vec![0u8; 36];
    response[0] = 0; // message tag
    response[1] = 0; // no errors
    response[2] = 0x04; // max privilege: admin
    response[4..8].copy_from_slice(&console_id.to_le_bytes());
    response[8..12].copy_from_slice(&session.bmc_id.to_le_bytes());
    response[15] = 8;
    response[16] = suite.auth_alg();
    response[23] = 8;
    response[24] = suite.integrity_alg();
    response[31] = 8;
    response[32] = suite.crypt_alg();
    build_rmcp_plain(0x11, &response)
}

fn handle_rakp1(
    session: &mut MockSession,
    shared: &Arc<Mutex<MockShared>>,
    payload: &[u8],
) -> Vec<u8> {
    let shared = shared.lock().expect("mock state");
    let suite = shared.config.suite;
    let digest_len = suite.digest_len();
    let ulen = payload.get(27).copied().unwrap_or(0);
    let ulen_usize = usize::from(ulen);
    if payload.len() < 28 + ulen_usize {
        return build_rmcp_plain(0x13, &[0, 0x0f, 0, 0]);
    }
    let bmc_id_in_request = le_u32(&payload[4..8]);
    if bmc_id_in_request != session.bmc_id {
        let mut response = vec![0u8; 8];
        response[1] = 0x02; // invalid session id
        return build_rmcp_plain(0x13, &response);
    }

    session.console_rand.copy_from_slice(&payload[8..24]);
    session.role = payload[24];
    session.username = payload[28..28 + ulen_usize].to_vec();
    session.bmc_rand = [
        0x10, 0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e,
        0x1f,
    ];
    session.guid = [
        0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x2b, 0x2c, 0x2d, 0x2e,
        0x2f,
    ];

    let password = if session.username == shared.config.username.as_bytes() {
        shared.config.password.as_str()
    } else {
        "wrong-password-for-unknown-user"
    };
    session.kuid = kuid_from_password(password);

    let mut input = Vec::new();
    input.extend_from_slice(&session.console_id.to_le_bytes());
    input.extend_from_slice(&session.bmc_id.to_le_bytes());
    input.extend_from_slice(&session.console_rand);
    input.extend_from_slice(&session.bmc_rand);
    input.extend_from_slice(&session.guid);
    input.push(session.role);
    input.push(ulen);
    input.extend_from_slice(&session.username);
    let key_exchange = hmac_digest(suite, &session.kuid, &input);

    let mut rakp3_input = Vec::new();
    rakp3_input.extend_from_slice(&session.bmc_rand);
    rakp3_input.extend_from_slice(&session.console_id.to_le_bytes());
    rakp3_input.push(session.role);
    rakp3_input.push(ulen);
    rakp3_input.extend_from_slice(&session.username);
    session.expected_rakp3 = hmac_digest(suite, &session.kuid, &rakp3_input);

    let mut sik_input = Vec::new();
    sik_input.extend_from_slice(&session.console_rand);
    sik_input.extend_from_slice(&session.bmc_rand);
    sik_input.push(session.role);
    sik_input.push(ulen);
    sik_input.extend_from_slice(&session.username);
    session.sik = hmac_digest(suite, &session.kuid, &sik_input);
    session.k1 = hmac_digest(suite, &session.sik, &[0x01; 20]);
    session.k2 = hmac_digest(suite, &session.sik, &[0x02; 20]);

    let mut response = vec![0u8; 40 + digest_len];
    response[1] = 0;
    response[4..8].copy_from_slice(&session.console_id.to_le_bytes());
    response[8..24].copy_from_slice(&session.bmc_rand);
    response[24..40].copy_from_slice(&session.guid);
    response[40..40 + digest_len].copy_from_slice(&key_exchange[..digest_len]);
    build_rmcp_plain(0x13, &response)
}

fn handle_rakp3(
    session: &mut MockSession,
    shared: &Arc<Mutex<MockShared>>,
    payload: &[u8],
) -> Vec<u8> {
    let suite = shared.lock().expect("mock state").config.suite;
    let digest_len = suite.digest_len();
    let authcode_len = suite.authcode_len();
    let mut response = vec![0u8; 8 + authcode_len];
    response[4..8].copy_from_slice(&session.console_id.to_le_bytes());

    if payload.len() < 8 + digest_len
        || le_u32(&payload[4..8]) != session.bmc_id
        || session.expected_rakp3.len() != digest_len
        || !constant_time_eq(&session.expected_rakp3, &payload[8..8 + digest_len])
    {
        response[1] = 0x0a; // unauthorized role / failed authentication
        return build_rmcp_plain(0x15, &response);
    }

    let mut input = Vec::new();
    input.extend_from_slice(&session.console_rand);
    input.extend_from_slice(&session.bmc_id.to_le_bytes());
    input.extend_from_slice(&session.guid);
    let icv = hmac_digest(suite, &session.sik, &input);
    response[1] = 0;
    response[8..8 + authcode_len].copy_from_slice(&icv[..authcode_len]);
    session.active = true;
    build_rmcp_plain(0x15, &response)
}

fn handle_active(
    session: &MockSession,
    shared: &Arc<Mutex<MockShared>>,
    data: &[u8],
    seq: u32,
    payload_len: usize,
) -> Option<Vec<u8>> {
    let suite = shared.lock().expect("mock state").config.suite;
    let authcode_len = suite.authcode_len();
    let payload_end = 16 + payload_len;
    if data.len() < payload_end + 2 + authcode_len {
        return None;
    }
    let auth_start = data.len() - authcode_len;
    let trailer = &data[payload_end..auth_start];
    if trailer.len() < 2 {
        return None;
    }
    let pad_len = usize::from(trailer[trailer.len() - 2]);
    if trailer.len() != pad_len + 2
        || trailer.last().copied() != Some(0x07)
        || !trailer[..pad_len].iter().all(|byte| *byte == 0xff)
    {
        return None;
    }
    let expected = hmac_digest(suite, &session.k1, &data[4..auth_start]);
    if !constant_time_eq(&expected[..authcode_len], &data[auth_start..]) {
        return None;
    }
    let plain = decrypt_payload(&session.k2, &data[16..payload_end]).ok()?;
    if plain.len() < 7 || checksum(&plain[..3]) != 0 || checksum(&plain[3..]) != 0 {
        return None;
    }
    let netfn = plain[1] >> 2;
    let rq_seq = plain[4] >> 2;
    let cmd = plain[5];
    let command_data = &plain[6..plain.len() - 1];

    let (ccode, response_data) = process_command(shared, netfn, cmd, command_data);

    let mut response = Vec::with_capacity(8 + response_data.len());
    response.push(0x81);
    response.push((netfn | 1) << 2);
    response.push(0);
    response.push(0x20);
    response.push((rq_seq & 0x3f) << 2);
    response.push(cmd);
    response.push(ccode);
    response.extend_from_slice(&response_data);
    response[2] = checksum(&response[..2]);
    let csum2 = checksum(&response[3..]);
    response.push(csum2);

    Some(build_active_response(session, suite, seq, &response))
}

fn process_command(
    shared: &Arc<Mutex<MockShared>>,
    netfn: u8,
    cmd: u8,
    data: &[u8],
) -> (u8, Vec<u8>) {
    let mut shared = shared.lock().expect("mock state");
    shared.record(netfn, cmd, data);
    match (netfn, cmd) {
        (0x06, 0x3b) => {
            // Set Session Privilege Level
            if data.first().copied() == Some(0x04) {
                (0x00, vec![0x04])
            } else {
                (0xcc, Vec::new())
            }
        }
        (0x06, 0x3c) => {
            // Close Session
            shared.close_sessions += 1;
            (0x00, Vec::new())
        }
        (0x06, 0x01) => {
            // Get Device ID
            let device_id = vec![
                0x20, 0x01, 0x02, 0x03, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            ];
            (0x00, device_id)
        }
        (0x30, 0x30) => {
            // Dell OEM fan control
            match data {
                [0x01, 0x00] => shared.fan_auto_disabled = true,
                [0x01, 0x01] => shared.fan_auto_disabled = false,
                [0x02, 0xff, percent] => {
                    shared.fan_speeds = [*percent; 6];
                }
                [0x02, zone, percent] if *zone < 6 => {
                    shared.fan_speeds[usize::from(*zone)] = *percent;
                }
                _ => return (0xcc, Vec::new()),
            }
            (0x00, Vec::new())
        }
        (0x0a, 0x20) => {
            // Get SDR Repository Info
            let count = u16::try_from(shared.records.len()).expect("record count");
            let mut response = vec![0u8; 15];
            response[0] = 0x51;
            response[1..3].copy_from_slice(&count.to_le_bytes());
            response[13] = 0x02; // supports reserve / partial reads
            (0x00, response)
        }
        (0x0a, 0x22) => {
            // Reserve SDR Repository
            shared.next_reservation = shared.next_reservation.wrapping_add(1);
            if shared.next_reservation == 0 {
                shared.next_reservation = 1;
            }
            shared.reservation = shared.next_reservation;
            (0x00, shared.reservation.to_le_bytes().to_vec())
        }
        (0x0a, 0x23) => {
            // Get SDR
            if data.len() < 6 {
                return (0xc7, Vec::new());
            }
            let reservation = le_u16(&data[0..2]);
            let record_id = le_u16(&data[2..4]);
            let offset = usize::from(data[4]);
            let length = data[5];
            if reservation != shared.reservation {
                return (0xc5, Vec::new());
            }
            if length > MAX_SDR_CHUNK {
                return (0xca, Vec::new());
            }
            let record = if record_id == 0 {
                shared.records.first()
            } else {
                shared.records.iter().find(|entry| entry.id == record_id)
            };
            let Some(record) = record else {
                return (0xcb, Vec::new());
            };
            let end = offset.saturating_add(usize::from(length));
            if end > record.bytes.len() {
                return (0xca, Vec::new());
            }
            let mut response = Vec::with_capacity(2 + usize::from(length));
            response.extend_from_slice(&record.next_id.to_le_bytes());
            response.extend_from_slice(&record.bytes[offset..end]);
            (0x00, response)
        }
        (0x04, 0x2d) => {
            // Get Sensor Reading
            let Some(sensor) = data.first().and_then(|num| shared.sensor(*num)) else {
                return (0xcb, Vec::new());
            };
            (0x00, vec![sensor.raw, sensor.flags, sensor.thresh_status])
        }
        (0x04, 0x27) => {
            // Get Sensor Threshold
            let Some(sensor) = data.first().and_then(|num| shared.sensor(*num)) else {
                return (0xcb, Vec::new());
            };
            match sensor.thresholds {
                Some(thresholds) => (0x00, thresholds.to_vec()),
                None => (0xcb, Vec::new()),
            }
        }
        _ => (0xc1, Vec::new()),
    }
}

fn is_auth_err(err: &DecfanError) -> bool {
    matches!(err, DecfanError::Auth(_))
}

#[test]
fn handshake_and_encrypted_command_suite3() {
    let mock = MockBmc::with_defaults(CipherSuite::Suite3);
    let client = mock.client(CipherSuite::Suite3);
    let mut session = client.session().expect("suite 3 handshake");

    let device = session.command_ok(0x06, 0x01, &[]).expect("Get Device ID");
    assert_eq!(device[0], 0x20);
    drop(session);

    let shared = mock.lock();
    assert_eq!(shared.open_sessions, 1);
    assert_eq!(shared.close_sessions, 1);
    assert!(
        shared
            .commands
            .iter()
            .any(|cmd| cmd.netfn == 0x06 && cmd.cmd == 0x3b && cmd.data == [0x04])
    );
    assert!(
        shared
            .commands
            .iter()
            .any(|cmd| cmd.netfn == 0x06 && cmd.cmd == 0x3c)
    );
}

#[test]
fn handshake_and_encrypted_command_suite17() {
    let mock = MockBmc::with_defaults(CipherSuite::Suite17);
    let client = mock.client(CipherSuite::Suite17);
    let mut session = client.session().expect("suite 17 handshake");
    let device = session.command_ok(0x06, 0x01, &[]).expect("Get Device ID");
    assert_eq!(device[0], 0x20);
    drop(session);

    let shared = mock.lock();
    assert_eq!(shared.open_sessions, 1);
    assert_eq!(shared.close_sessions, 1);
}

#[test]
fn wrong_password_fails_rakp2_integrity_check() {
    let mock = MockBmc::with_defaults(CipherSuite::Suite3);
    let client = mock.client_with_password("definitely-wrong", CipherSuite::Suite3);
    let Err(err) = client.session() else {
        panic!("wrong password must not succeed");
    };
    assert!(is_auth_err(&err), "unexpected error: {err}");
    assert!(
        err.to_string().contains("RAKP 2"),
        "unexpected error: {err}"
    );
    {
        let shared = mock.lock();
        assert!(shared.open_sessions >= 1);
        assert!(
            shared.commands.is_empty(),
            "a failed RAKP handshake must not send any active IPMI command"
        );
    }

    // A subsequent attempt with the right password must still work.
    let good = mock.client(CipherSuite::Suite3);
    let mut session = good.session().expect("correct password");
    let _ = session.command_ok(0x06, 0x01, &[]).expect("device id");
    drop(session);
    let shared = mock.lock();
    assert!(
        shared
            .commands
            .iter()
            .any(|cmd| cmd.netfn == 0x06 && cmd.cmd == 0x3b && cmd.data == [0x04])
    );
    assert_eq!(shared.close_sessions, 1);
}

#[test]
fn wrong_password_suite17_fails_rakp2() {
    let mock = MockBmc::with_defaults(CipherSuite::Suite17);
    let client = mock.client_with_password("nope", CipherSuite::Suite17);
    let Err(err) = client.session() else {
        panic!("wrong password must not succeed");
    };
    assert!(is_auth_err(&err));
}

#[test]
fn suite_mismatch_is_reported_as_authentication_error() {
    let mock = MockBmc::with_defaults(CipherSuite::Suite3);
    let client = mock.client(CipherSuite::Suite17);
    let Err(err) = client.session() else {
        panic!("mismatched suite must not succeed");
    };
    assert!(is_auth_err(&err), "unexpected error: {err}");
    assert!(err.to_string().contains("negotiated algorithms"));
}

#[test]
fn fan_commands_match_original_sequences() {
    let mock = MockBmc::with_defaults(CipherSuite::Suite3);
    let client = mock.client(CipherSuite::Suite3);

    // Validation happens before opening any session.
    assert!(bmc::set_all_fans(&client, 9).is_err());
    assert!(bmc::set_all_fans(&client, 101).is_err());
    assert!(bmc::set_single_fan(&client, 6, 50).is_err());
    assert!(bmc::set_single_fan(&client, -1, 50).is_err());
    assert!(bmc::set_single_fan(&client, 0, 9).is_err());
    assert_eq!(mock.lock().open_sessions, 0);
    assert!(mock.lock().commands.is_empty());

    // All fans: disable auto + 0x02 0xff NN.
    assert_eq!(bmc::set_all_fans(&client, 45).unwrap(), 45);
    assert_eq!(
        mock.fan_commands(),
        vec![vec![0x01, 0x00], vec![0x02, 0xff, 45]]
    );
    {
        let shared = mock.lock();
        assert!(shared.fan_auto_disabled);
        assert_eq!(shared.fan_speeds, [45; 6]);
    }

    // Single fan: disable auto + 0x02 0N NN, with N = zero-based index.
    mock.clear_commands();
    assert_eq!(bmc::set_single_fan(&client, 2, 60).unwrap(), (2, 60));
    assert_eq!(
        mock.fan_commands(),
        vec![vec![0x01, 0x00], vec![0x02, 0x02, 60]]
    );
    {
        let shared = mock.lock();
        assert!(shared.fan_auto_disabled);
        assert_eq!(shared.fan_speeds, [45, 45, 60, 45, 45, 45]);
    }

    // Boundaries 10 and 100 are accepted.
    assert_eq!(bmc::set_single_fan(&client, 5, 10).unwrap(), (5, 10));
    assert_eq!(bmc::set_single_fan(&client, 0, 100).unwrap(), (0, 100));

    // Reset to auto: 0x01 0x01 only.
    mock.clear_commands();
    bmc::reset_fans_to_auto(&client).unwrap();
    assert_eq!(mock.fan_commands(), vec![vec![0x01, 0x01]]);
    {
        let shared = mock.lock();
        assert!(!shared.fan_auto_disabled);
    }
}

#[test]
fn preset_applies_per_fan_sequence_in_one_session() {
    let mock = MockBmc::with_defaults(CipherSuite::Suite3);
    let client = mock.client(CipherSuite::Suite3);
    let preset = PRESETS[2]; // One Node (R)
    let sessions_before = mock.lock().open_sessions;
    bmc::apply_preset(&client, &preset).unwrap();

    let mut expected = Vec::new();
    for (index, speed) in preset.speeds.iter().copied().enumerate() {
        expected.push(vec![0x01, 0x00]);
        expected.push(vec![0x02, u8::try_from(index).unwrap(), speed]);
    }
    assert_eq!(mock.fan_commands(), expected);
    let shared = mock.lock();
    assert_eq!(shared.open_sessions, sessions_before + 1);
    assert_eq!(shared.fan_speeds, preset.speeds);
    assert!(shared.fan_auto_disabled);
}

#[test]
fn sensors_are_decoded_filtered_and_formatted() {
    let mock = MockBmc::with_defaults(CipherSuite::Suite3);
    let client = mock.client(CipherSuite::Suite3);
    let sensors = bmc::fetch_sensors(&client).expect("fetch sensors");

    let names: Vec<&str> = sensors.iter().map(|sensor| sensor.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "Temp Inlet",
            "RPM Fan1",
            "Voltage 12V",
            "Current PS1",
            "CPU Temp",
            "Board Fan1",
            "Temp Discrete"
        ]
    );

    let temp = &sensors[0];
    assert_eq!(temp.reading, "24.000");
    assert_eq!(temp.unit, "degrees C");
    assert_eq!(temp.status, "ok");
    assert_eq!(temp.lower_critical, "5.000");
    assert_eq!(temp.lower_non_critical, "10.000");
    assert_eq!(temp.upper_non_critical, "80.000");
    assert_eq!(temp.upper_critical, "90.000");

    let rpm = &sensors[1];
    assert_eq!(rpm.reading, "4200.000");
    assert_eq!(rpm.unit, "RPM");
    assert_eq!(rpm.status, "ok");
    assert_eq!(rpm.lower_critical, "1500.000");
    assert_eq!(rpm.lower_non_critical, "2000.000");
    assert_eq!(rpm.upper_non_critical, "4500.000");
    assert_eq!(rpm.upper_critical, "5000.000");

    let voltage = &sensors[2];
    assert_eq!(voltage.reading, "12.000");
    assert_eq!(voltage.unit, "Volts");
    assert_eq!(voltage.status, "cr");
    assert_eq!(voltage.lower_critical, "9.000");
    assert_eq!(voltage.lower_non_critical, "10.000");
    assert_eq!(voltage.upper_non_critical, "13.000");
    assert_eq!(voltage.upper_critical, "14.000");

    let current = &sensors[3];
    assert_eq!(current.reading, "2.500");
    assert_eq!(current.unit, "Amps");
    assert_eq!(current.status, "ok");
    assert_eq!(current.lower_critical, "1.500");
    assert_eq!(current.lower_non_critical, "2.000");
    assert_eq!(current.upper_non_critical, "4.000");
    assert_eq!(current.upper_critical, "4.500");

    let unavailable = &sensors[4];
    assert_eq!(unavailable.reading, "na");
    assert_eq!(unavailable.unit, "degrees C");
    assert_eq!(unavailable.status, "na");
    assert_eq!(unavailable.lower_critical, "na");
    assert_eq!(unavailable.lower_non_critical, "na");
    assert_eq!(unavailable.upper_non_critical, "na");
    assert_eq!(unavailable.upper_critical, "na");

    // The original app filters the whole ipmitool line, so fan rows whose name
    // has no keyword are kept because their unit is RPM.
    let board_fan = &sensors[5];
    assert_eq!(board_fan.unit, "RPM");
    assert_eq!(board_fan.reading, "50.000");

    let discrete = &sensors[6];
    assert_eq!(discrete.reading, "0x00");
    assert_eq!(discrete.unit, "discrete");
    assert_eq!(discrete.status, "ok");
    assert_eq!(discrete.lower_critical, "na");
    assert_eq!(discrete.upper_critical, "na");
}

fn web_config(mock: &MockBmc, lang: Lang) -> ResolvedConfig {
    ResolvedConfig {
        host: "127.0.0.1".to_string(),
        port: mock.port(),
        username: "root".to_string(),
        password: "calvin".to_string(),
        cipher_suite: CipherSuite::Suite3,
        lang,
    }
}

async fn body_bytes(response: axum::response::Response) -> Vec<u8> {
    axum::body::to_bytes(response.into_body(), usize::from(u16::MAX) * 16)
        .await
        .expect("read body")
        .to_vec()
}

async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = body_bytes(response).await;
    serde_json::from_slice(&bytes).expect("json body")
}

fn get_request(uri: &str, host: &str) -> Request<Body> {
    Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", host)
        .body(Body::empty())
        .expect("request")
}

fn post_json_request(uri: &str, host: &str, origin: Option<&str>, body: &str) -> Request<Body> {
    let mut builder = Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", host)
        .header("content-type", "application/json");
    if let Some(origin) = origin {
        builder = builder.header("origin", origin);
    }
    builder.body(Body::from(body.to_string())).expect("request")
}

#[tokio::test]
async fn web_ui_serves_assets_and_enforces_host_origin_checks() {
    let mock = MockBmc::with_defaults(CipherSuite::Suite3);
    let app = decfan::web::router(web_config(&mock, Lang::En));
    let host = "127.0.0.1:8080";
    let origin = "http://127.0.0.1:8080";

    // Static assets
    let response = app
        .clone()
        .oneshot(get_request("/", host))
        .await
        .expect("GET /");
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    assert!(content_type.contains("text/html"));
    let html = String::from_utf8(body_bytes(response).await).unwrap();
    assert!(html.contains("decfan"));
    assert!(html.contains("/app.js"));

    let response = app
        .clone()
        .oneshot(get_request("/style.css", host))
        .await
        .expect("GET /style.css");
    assert_eq!(response.status(), StatusCode::OK);
    let response = app
        .clone()
        .oneshot(get_request("/app.js", host))
        .await
        .expect("GET /app.js");
    assert_eq!(response.status(), StatusCode::OK);

    // Info endpoint
    let response = app
        .clone()
        .oneshot(get_request("/api/info", host))
        .await
        .expect("GET /api/info");
    assert_eq!(response.status(), StatusCode::OK);
    let info = body_json(response).await;
    assert_eq!(info["lang"], "en");
    assert_eq!(info["host"], "127.0.0.1");
    assert_eq!(info["idrac_url"], "http://127.0.0.1/");
    assert_eq!(info["presets"].as_array().unwrap().len(), 5);
    assert_eq!(info["presets"][0]["key"], "silent");
    assert_eq!(info["presets"][0]["speeds"][0], 15);

    // Host header validation (DNS rebinding protection)
    let response = app
        .clone()
        .oneshot(get_request("/api/info", "evil.example:8080"))
        .await
        .expect("GET /api/info evil host");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = app
        .clone()
        .oneshot(get_request("/api/info", "localhost:8080"))
        .await
        .expect("GET /api/info localhost");
    assert_eq!(response.status(), StatusCode::OK);

    // POST without Origin or with a foreign Origin is rejected.
    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/fans/all",
            host,
            None,
            r#"{"percent":45}"#,
        ))
        .await
        .expect("POST no origin");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/fans/all",
            host,
            Some("http://evil.example"),
            r#"{"percent":45}"#,
        ))
        .await
        .expect("POST foreign origin");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/fans/all",
            host,
            Some("http://127.0.0.1:9999"),
            r#"{"percent":45}"#,
        ))
        .await
        .expect("POST wrong origin port");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(
        mock.fan_commands().is_empty(),
        "rejected requests must not touch the BMC"
    );
    assert_eq!(mock.lock().open_sessions, 0);

    // Same-origin POST succeeds and reaches the mock BMC.
    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/fans/all",
            host,
            Some(origin),
            r#"{"percent":45}"#,
        ))
        .await
        .expect("POST all fans");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["ok"], true);
    assert_eq!(json["percent"], 45);
    assert_eq!(
        mock.fan_commands(),
        vec![vec![0x01, 0x00], vec![0x02, 0xff, 45]]
    );
    assert_eq!(mock.lock().fan_speeds, [45; 6]);

    // Single fan
    mock.clear_commands();
    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/fans/one",
            host,
            Some(origin),
            r#"{"fan":2,"percent":60}"#,
        ))
        .await
        .expect("POST one fan");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["fan"], 2);
    assert_eq!(json["percent"], 60);
    assert_eq!(
        mock.fan_commands(),
        vec![vec![0x01, 0x00], vec![0x02, 0x02, 60]]
    );
    assert_eq!(mock.lock().fan_speeds[2], 60);

    // Preset
    mock.clear_commands();
    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/fans/preset",
            host,
            Some(origin),
            r#"{"preset":"silent"}"#,
        ))
        .await
        .expect("POST preset");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["preset"], "silent");
    assert_eq!(json["speeds"], serde_json::json!([15, 15, 15, 15, 15, 15]));
    assert_eq!(mock.fan_commands().len(), 12);
    assert_eq!(mock.lock().fan_speeds, [15; 6]);

    // Invalid speed -> 400 and no commands sent.
    mock.clear_commands();
    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/fans/all",
            host,
            Some(origin),
            r#"{"percent":5}"#,
        ))
        .await
        .expect("POST invalid speed");
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = body_json(response).await;
    assert_eq!(json["ok"], false);
    assert_eq!(json["kind"], "invalid_input");
    assert!(
        mock.fan_commands().is_empty(),
        "out-of-range speed must not send any command"
    );

    // Unknown preset -> 400
    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/fans/preset",
            host,
            Some(origin),
            r#"{"preset":"turbo"}"#,
        ))
        .await
        .expect("POST unknown preset");
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    // Reset to auto
    mock.clear_commands();
    let response = app
        .clone()
        .oneshot(post_json_request("/api/fans/auto", host, Some(origin), ""))
        .await
        .expect("POST auto");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(mock.fan_commands(), vec![vec![0x01, 0x01]]);
    assert!(!mock.lock().fan_auto_disabled);

    // Sensors: first call scans SDR, second call uses the cached descriptors.
    mock.clear_commands();
    let response = app
        .clone()
        .oneshot(get_request("/api/sensors", host))
        .await
        .expect("GET /api/sensors");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    let sensors = json["sensors"].as_array().unwrap();
    assert_eq!(sensors.len(), 7);
    assert_eq!(sensors[0]["name"], "Temp Inlet");
    assert_eq!(sensors[0]["reading"], "24.000");
    assert_eq!(sensors[0]["lower_critical"], "5.000");
    assert_eq!(sensors[2]["status"], "cr");
    assert_eq!(sensors[4]["reading"], "na");
    // Fan rows are kept because their unit is RPM even when the name has no
    // filter keyword (the original app filtered the whole ipmitool line).
    assert_eq!(sensors[5]["name"], "Board Fan1");
    assert_eq!(sensors[5]["unit"], "RPM");
    let sdr_reads_after_first = mock
        .lock()
        .commands
        .iter()
        .filter(|cmd| cmd.netfn == 0x0a && cmd.cmd == 0x23)
        .count();
    assert!(sdr_reads_after_first > 0);

    mock.clear_commands();
    let response = app
        .clone()
        .oneshot(get_request("/api/sensors", host))
        .await
        .expect("GET /api/sensors cached");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["sensors"].as_array().unwrap().len(), 7);
    let sdr_reads_after_second = mock
        .lock()
        .commands
        .iter()
        .filter(|cmd| cmd.netfn == 0x0a && cmd.cmd == 0x23)
        .count();
    assert_eq!(
        sdr_reads_after_second, 0,
        "second call should reuse cached SDR descriptors"
    );

    // Missing Host header
    let request = Request::builder()
        .method("GET")
        .uri("/api/info")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn web_settings_api_manages_config_and_hides_password() {
    let mock = MockBmc::with_defaults(CipherSuite::Suite3);
    let dir = std::env::temp_dir().join(format!("decfan-web-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("config.toml");
    let settings = Settings::load_from(&path, &Overrides::default(), mock.port()).unwrap();
    let app = decfan::web::router_with_settings(settings, true);
    let host = "127.0.0.1:41234";
    let origin = "http://127.0.0.1:41234";

    // Unconfigured state is visible but contains no secret fields.
    let response = app
        .clone()
        .oneshot(get_request("/api/settings", host))
        .await
        .expect("GET settings");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["configured"], false);
    assert_eq!(json["has_password"], false);
    assert_eq!(json["password_saved"], false);
    assert_eq!(json["host"], serde_json::Value::Null);
    assert!(json.get("password").is_none());

    let response = app
        .clone()
        .oneshot(get_request("/api/info", host))
        .await
        .expect("GET info");
    let info = body_json(response).await;
    assert_eq!(info["configured"], false);
    assert_eq!(info["gui"], true);
    assert_eq!(info["host"], serde_json::Value::Null);

    // BMC endpoints fail cleanly before a host is configured.
    let response = app
        .clone()
        .oneshot(get_request("/api/sensors", host))
        .await
        .expect("GET sensors unconfigured");
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = body_json(response).await;
    assert_eq!(json["kind"], "config");
    assert_eq!(mock.lock().open_sessions, 0);

    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/fans/all",
            host,
            Some(origin),
            r#"{"percent":40}"#,
        ))
        .await
        .expect("POST fans unconfigured");
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(
        mock.fan_commands().is_empty(),
        "unconfigured settings must not send fan commands"
    );

    // Settings changes still require the same-origin check.
    let update = r#"{"host":"127.0.0.1","username":"root","cipher_suite":3,"password":"calvin","save_password":false}"#;
    let response = app
        .clone()
        .oneshot(post_json_request("/api/settings", host, None, update))
        .await
        .expect("POST settings no origin");
    assert_eq!(response.status(), StatusCode::FORBIDDEN);

    // Session-only password: kept in memory, absent from disk and responses.
    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/settings",
            host,
            Some(origin),
            update,
        ))
        .await
        .expect("POST settings");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["configured"], true);
    assert_eq!(json["host"], "127.0.0.1");
    assert_eq!(json["username"], "root");
    assert_eq!(json["has_password"], true);
    assert_eq!(json["password_saved"], false);
    // The initial language follows the system locale; only its shape is fixed.
    assert!(matches!(json["lang"].as_str(), Some("zh" | "en")));
    assert!(json.get("password").is_none());
    assert!(!json.to_string().contains("calvin"));
    let saved_text = std::fs::read_to_string(&path).unwrap();
    assert!(saved_text.contains("host = \"127.0.0.1\""));
    assert!(!saved_text.contains("calvin"));
    assert!(!saved_text.contains("password"));

    // The in-memory password is now used for real BMC traffic.
    let response = app
        .clone()
        .oneshot(get_request("/api/sensors", host))
        .await
        .expect("GET sensors configured");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["sensors"].as_array().unwrap().len(), 7);

    // Confirming "save" without retyping stores the session password.
    let save = r#"{"host":"127.0.0.1","username":"root","cipher_suite":17,"password":"","save_password":true}"#;
    let response = app
        .clone()
        .oneshot(post_json_request("/api/settings", host, Some(origin), save))
        .await
        .expect("POST settings save");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["has_password"], true);
    assert_eq!(json["password_saved"], true);
    assert_eq!(json["cipher_suite"], 17);
    assert!(!json.to_string().contains("calvin"));
    let saved_text = std::fs::read_to_string(&path).unwrap();
    assert!(saved_text.contains("calvin"));
    assert!(saved_text.contains("cipher_suite = 17"));

    // Invalid input is rejected without changing the file.
    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/settings",
            host,
            Some(origin),
            r#"{"host":"127.0.0.1","username":"root","cipher_suite":99,"password":"x","save_password":true}"#,
        ))
        .await
        .expect("POST settings invalid");
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = body_json(response).await;
    assert_eq!(json["kind"], "invalid_input");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        saved_text,
        "invalid update must not rewrite the config file"
    );

    // A blank password with "save" unchecked keeps working for this session
    // but removes the saved copy from disk.
    let unsave = r#"{"host":"127.0.0.1","username":"root","cipher_suite":3,"save_password":false}"#;
    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/settings",
            host,
            Some(origin),
            unsave,
        ))
        .await
        .expect("POST settings uncheck save");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["has_password"], true);
    assert_eq!(json["password_saved"], false);
    assert_eq!(json["configured"], true);
    let saved_text = std::fs::read_to_string(&path).unwrap();
    assert!(!saved_text.contains("calvin"));
    assert!(!saved_text.contains("password"));
    let response = app
        .clone()
        .oneshot(get_request("/api/sensors", host))
        .await
        .expect("GET sensors with session-only password");
    assert_eq!(response.status(), StatusCode::OK);

    // A fresh process loading the same file has no password and is
    // unconfigured again, even though the host and user were saved.
    let reloaded = Settings::load_from(&path, &Overrides::default(), mock.port()).unwrap();
    assert!(!reloaded.view().has_password);
    assert!(!reloaded.view().configured);
    let app2 = decfan::web::router_with_settings(reloaded, false);
    let response = app2
        .clone()
        .oneshot(get_request("/api/settings", host))
        .await
        .expect("GET settings after reload");
    let json = body_json(response).await;
    assert_eq!(json["host"], "127.0.0.1");
    assert_eq!(json["has_password"], false);
    assert_eq!(json["configured"], false);
    let response = app2
        .clone()
        .oneshot(get_request("/api/sensors", host))
        .await
        .expect("GET sensors after reload");
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let json = body_json(response).await;
    assert_eq!(json["kind"], "config");

    // Language changes are exposed through /api/info and persisted.
    for lang in ["en", "zh"] {
        let body = format!(r#"{{"lang":"{lang}"}}"#);
        let response = app
            .clone()
            .oneshot(post_json_request("/api/lang", host, Some(origin), &body))
            .await
            .expect("POST lang");
        assert_eq!(response.status(), StatusCode::OK);
        let json = body_json(response).await;
        assert_eq!(json["lang"], lang);
        let saved_text = std::fs::read_to_string(&path).unwrap();
        assert!(saved_text.contains(&format!("lang = \"{lang}\"")));
        let response = app
            .clone()
            .oneshot(get_request("/api/info", host))
            .await
            .expect("GET info lang");
        let info = body_json(response).await;
        assert_eq!(info["lang"], lang);
    }
    let response = app
        .clone()
        .oneshot(post_json_request(
            "/api/lang",
            host,
            Some(origin),
            r#"{"lang":"fr"}"#,
        ))
        .await
        .expect("POST lang invalid");
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn web_ui_sensor_refresh_works_with_suite17() {
    let mock = MockBmc::with_defaults(CipherSuite::Suite17);
    let mut config = web_config(&mock, Lang::Zh);
    config.cipher_suite = CipherSuite::Suite17;
    let app = decfan::web::router(config);
    let response = app
        .oneshot(get_request("/api/sensors", "127.0.0.1:8080"))
        .await
        .expect("GET sensors");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["sensors"].as_array().unwrap().len(), 7);
}
