//! IPMI over LAN (RMCP+) client implementing Open Session, RAKP 1-4 and
//! encrypted/authenticated IPMI messaging.
//!
//! The wire format follows the IPMI 2.0 specification and was cross-checked
//! against ipmitool's `lanplus` plugin for interoperability with Dell iDRAC.

use std::fmt;
use std::io::ErrorKind;
use std::net::{ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use rand::{RngCore, rngs::OsRng};

use super::crypto::{CipherSuite, constant_time_eq, decrypt_payload, encrypt_payload, hmac_digest};
use crate::error::{DecfanError, Result, completion_code_name};

const RMCP_HEADER: [u8; 4] = [0x06, 0x00, 0xff, 0x07];
const AUTH_TYPE_RMCP_PLUS: u8 = 0x06;

const PAYLOAD_IPMI: u8 = 0x00;
const PAYLOAD_OPEN_SESSION_REQUEST: u8 = 0x10;
const PAYLOAD_OPEN_SESSION_RESPONSE: u8 = 0x11;
const PAYLOAD_RAKP_1: u8 = 0x12;
const PAYLOAD_RAKP_2: u8 = 0x13;
const PAYLOAD_RAKP_3: u8 = 0x14;
const PAYLOAD_RAKP_4: u8 = 0x15;

const FLAG_ENCRYPTED: u8 = 0x80;
const FLAG_AUTHENTICATED: u8 = 0x40;

const PRIVILEGE_ADMIN: u8 = 0x04;
const ROLE_LOOKUP_BY_NAME: u8 = 0x10;

const NETFN_APP: u8 = 0x06;
const CMD_SET_SESSION_PRIVILEGE: u8 = 0x3b;
const CMD_CLOSE_SESSION: u8 = 0x3c;

const IPMI_BMC_ADDRESS: u8 = 0x20;
const IPMI_REMOTE_SOFTWARE_ID: u8 = 0x81;

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(2);
const DEFAULT_RETRIES: usize = 3;

/// Connection parameters for a BMC. Cheap to clone and safe to share between
/// threads; every call to [`IpmiClient::session`] opens a fresh IPMI session.
#[derive(Clone)]
pub struct IpmiClient {
    host: String,
    port: u16,
    username: String,
    password: String,
    suite: CipherSuite,
    timeout: Duration,
    retries: usize,
}

impl fmt::Debug for IpmiClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IpmiClient")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("suite", &self.suite)
            .field("timeout", &self.timeout)
            .field("retries", &self.retries)
            .finish()
    }
}

impl IpmiClient {
    /// Create a client for `host:port` using the given credentials.
    #[must_use]
    pub fn new(
        host: impl Into<String>,
        port: u16,
        username: impl Into<String>,
        password: impl Into<String>,
        suite: CipherSuite,
    ) -> Self {
        Self {
            host: host.into(),
            port: if port == 0 { 623 } else { port },
            username: username.into(),
            password: password.into(),
            suite,
            timeout: DEFAULT_TIMEOUT,
            retries: DEFAULT_RETRIES,
        }
    }

    /// Override the per-datagram receive timeout (mainly for tests).
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Override the number of retries (mainly for tests).
    #[must_use]
    pub fn with_retries(mut self, retries: usize) -> Self {
        self.retries = retries;
        self
    }

    /// Host name or IP address as configured.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// UDP port (usually 623).
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Negotiated cipher suite preference.
    #[must_use]
    pub fn cipher_suite(&self) -> CipherSuite {
        self.suite
    }

    /// Open a new RMCP+ session and raise its privilege level to ADMIN.
    ///
    /// # Errors
    /// Returns [`DecfanError::Io`] if the host cannot be resolved or the socket
    /// cannot be created, [`DecfanError::Timeout`] if the BMC does not answer,
    /// [`DecfanError::Auth`] if RAKP authentication fails, or
    /// [`DecfanError::Protocol`] for malformed or unexpected responses.
    pub fn session(&self) -> Result<IpmiSession> {
        let target = (self.host.as_str(), self.port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| DecfanError::Ipmi(format!("cannot resolve host {}", self.host)))?;
        let bind_addr = if target.is_ipv6() {
            "[::]:0"
        } else {
            "0.0.0.0:0"
        };
        let socket = UdpSocket::bind(bind_addr)?;
        socket.connect(target)?;

        let mut session = IpmiSession {
            socket,
            suite: self.suite,
            username: self.username.as_bytes().to_vec(),
            kuid: {
                let mut key = self.password.as_bytes().to_vec();
                key.truncate(20);
                key.resize(20, 0);
                key
            },
            k1: Vec::new(),
            k2: Vec::new(),
            sik: Vec::new(),
            console_id: 0,
            bmc_id: 0,
            console_rand: [0; 16],
            bmc_rand: [0; 16],
            guid: [0; 16],
            role: 0,
            out_seq: 0,
            rq_seq: 1,
            timeout: self.timeout,
            retries: self.retries,
            active: false,
            closed: false,
        };

        let mut last_err = None;
        for _ in 0..=self.retries {
            match session.handshake() {
                Ok(()) => {
                    last_err = None;
                    break;
                }
                Err(err @ DecfanError::Timeout) => {
                    last_err = Some(err);
                    session.reset_handshake_state();
                }
                Err(err) => return Err(err),
            }
        }
        if let Some(err) = last_err {
            return Err(err);
        }

        // ipmitool raises the privilege level after RAKP completes.
        let reply = session.command(NETFN_APP, CMD_SET_SESSION_PRIVILEGE, &[PRIVILEGE_ADMIN])?;
        if reply.ccode != 0 {
            return Err(DecfanError::Completion {
                command: CMD_SET_SESSION_PRIVILEGE,
                code: reply.ccode,
                name: completion_code_name(reply.ccode),
            });
        }
        if reply.data.first().copied() != Some(PRIVILEGE_ADMIN) {
            return Err(DecfanError::Protocol(format!(
                "BMC granted privilege level 0x{:02x} instead of ADMIN",
                reply.data.first().copied().unwrap_or(0)
            )));
        }
        Ok(session)
    }
}

/// A live RMCP+ session. Sends Close Session on drop when still active.
pub struct IpmiSession {
    socket: UdpSocket,
    suite: CipherSuite,
    username: Vec<u8>,
    kuid: Vec<u8>,
    k1: Vec<u8>,
    k2: Vec<u8>,
    sik: Vec<u8>,
    console_id: u32,
    bmc_id: u32,
    console_rand: [u8; 16],
    bmc_rand: [u8; 16],
    guid: [u8; 16],
    role: u8,
    out_seq: u32,
    rq_seq: u8,
    timeout: Duration,
    retries: usize,
    active: bool,
    closed: bool,
}

/// Decoded IPMI response including a non-zero completion code.
#[derive(Debug, Clone)]
pub struct IpmiReply {
    /// IPMI completion code.
    pub ccode: u8,
    /// Response data (without the completion code).
    pub data: Vec<u8>,
}

impl IpmiSession {
    fn reset_handshake_state(&mut self) {
        self.k1.clear();
        self.k2.clear();
        self.sik.clear();
        self.bmc_id = 0;
        self.out_seq = 0;
        self.rq_seq = 1;
        self.active = false;
        self.closed = false;
    }

    fn handshake(&mut self) -> Result<()> {
        self.reset_handshake_state();
        let mut id_bytes = [0u8; 4];
        OsRng.fill_bytes(&mut id_bytes);
        self.console_id = u32::from_le_bytes(id_bytes);
        if self.console_id == 0 {
            self.console_id = 0xa0a2_a3a4;
        }
        OsRng.fill_bytes(&mut self.console_rand);
        self.role = PRIVILEGE_ADMIN | ROLE_LOOKUP_BY_NAME;

        self.open_session()?;
        self.rakp1_rakp2()?;
        self.rakp3_rakp4()?;
        self.active = true;
        Ok(())
    }

    fn open_session(&mut self) -> Result<()> {
        let mut payload = vec![0u8; 32];
        payload[0] = 0x00; // message tag
        // Byte 1 stays 0 when requesting ADMIN: let the BMC pick the highest
        // privilege level supported by the requested algorithms (as ipmitool).
        payload[4..8].copy_from_slice(&self.console_id.to_le_bytes());
        payload[8] = 0x00;
        payload[11] = 8;
        payload[12] = self.suite.auth_alg();
        payload[16] = 0x01;
        payload[19] = 8;
        payload[20] = self.suite.integrity_alg();
        payload[24] = 0x02;
        payload[27] = 8;
        payload[28] = self.suite.crypt_alg();

        let packet = self.build_plain_packet(PAYLOAD_OPEN_SESSION_REQUEST, &payload);
        let response = self.send_and_receive(&packet, PAYLOAD_OPEN_SESSION_RESPONSE, None)?;
        let body = response.payload;
        if body.len() < 2 {
            return Err(DecfanError::Protocol(
                "Open Session response is too short".to_string(),
            ));
        }
        let rc = body[1];
        if rc != 0 {
            return Err(DecfanError::Auth(format!(
                "Open Session failed: {} (0x{rc:02x})",
                rakp_status_name(rc)
            )));
        }
        if body.len() < 36 {
            return Err(DecfanError::Protocol(
                "Open Session response is truncated".to_string(),
            ));
        }
        let console_id = le_u32(&body[4..8]);
        if console_id != self.console_id {
            return Err(DecfanError::Protocol(
                "Open Session response contains an unexpected console session id".to_string(),
            ));
        }
        self.bmc_id = le_u32(&body[8..12]);
        if self.bmc_id == 0 {
            return Err(DecfanError::Protocol(
                "Open Session response contains a zero BMC session id".to_string(),
            ));
        }
        if body[16] != self.suite.auth_alg()
            || body[24] != self.suite.integrity_alg()
            || body[32] != self.suite.crypt_alg()
        {
            return Err(DecfanError::Auth(format!(
                "BMC negotiated algorithms {}/{}/{} instead of requested {}/{}/{}",
                body[16],
                body[24],
                body[32],
                self.suite.auth_alg(),
                self.suite.integrity_alg(),
                self.suite.crypt_alg()
            )));
        }
        Ok(())
    }

    fn rakp1_rakp2(&mut self) -> Result<()> {
        let ulen = u8::try_from(self.username.len())
            .map_err(|_| DecfanError::Config("IPMI username is too long".to_string()))?;
        if self.username.len() > 16 {
            return Err(DecfanError::Config(
                "IPMI username must be at most 16 bytes".to_string(),
            ));
        }
        let mut payload = vec![0u8; 28 + self.username.len()];
        payload[0] = 0x00;
        payload[4..8].copy_from_slice(&self.bmc_id.to_le_bytes());
        // The RMCP+ handshake exchanges random numbers and the BMC GUID as
        // raw byte strings. They are used verbatim in the RAKP HMAC inputs.
        payload[8..24].copy_from_slice(&self.console_rand);
        payload[24] = self.role;
        payload[27] = ulen;
        payload[28..].copy_from_slice(&self.username);

        let packet = self.build_plain_packet(PAYLOAD_RAKP_1, &payload);
        let response = self.send_and_receive(&packet, PAYLOAD_RAKP_2, None)?;
        let body = response.payload;
        let digest_len = self.suite.digest_len();
        if body.len() < 2 {
            return Err(DecfanError::Protocol(
                "RAKP 2 message is too short".to_string(),
            ));
        }
        let rc = body[1];
        if rc != 0 {
            return Err(DecfanError::Auth(format!(
                "RAKP 2 failed: {} (0x{rc:02x})",
                rakp_status_name(rc)
            )));
        }
        if body.len() < 40 + digest_len {
            return Err(DecfanError::Protocol(
                "RAKP 2 message is truncated".to_string(),
            ));
        }
        if le_u32(&body[4..8]) != self.console_id {
            return Err(DecfanError::Protocol(
                "RAKP 2 message contains an unexpected console session id".to_string(),
            ));
        }

        self.bmc_rand.copy_from_slice(&body[8..24]);
        self.guid.copy_from_slice(&body[24..40]);

        let mut input = Vec::with_capacity(58 + self.username.len());
        input.extend_from_slice(&self.console_id.to_le_bytes());
        input.extend_from_slice(&self.bmc_id.to_le_bytes());
        input.extend_from_slice(&self.console_rand);
        input.extend_from_slice(&self.bmc_rand);
        input.extend_from_slice(&self.guid);
        input.push(self.role);
        input.push(ulen);
        input.extend_from_slice(&self.username);

        let expected = hmac_digest(self.suite, &self.kuid, &input);
        if !constant_time_eq(&expected[..digest_len], &body[40..40 + digest_len]) {
            return Err(DecfanError::Auth(
                "RAKP 2 integrity check failed (wrong username or password)".to_string(),
            ));
        }

        // Session integrity key.
        let mut sik_input = Vec::with_capacity(34 + self.username.len());
        sik_input.extend_from_slice(&self.console_rand);
        sik_input.extend_from_slice(&self.bmc_rand);
        sik_input.push(self.role);
        sik_input.push(ulen);
        sik_input.extend_from_slice(&self.username);
        self.sik = hmac_digest(self.suite, &self.kuid, &sik_input);
        self.k1 = hmac_digest(self.suite, &self.sik, &[0x01; 20]);
        self.k2 = hmac_digest(self.suite, &self.sik, &[0x02; 20]);
        Ok(())
    }

    fn rakp3_rakp4(&mut self) -> Result<()> {
        let ulen = u8::try_from(self.username.len())
            .map_err(|_| DecfanError::Config("IPMI username is too long".to_string()))?;
        let mut input = Vec::with_capacity(22 + self.username.len());
        input.extend_from_slice(&self.bmc_rand);
        input.extend_from_slice(&self.console_id.to_le_bytes());
        input.push(self.role);
        input.push(ulen);
        input.extend_from_slice(&self.username);
        let authcode = hmac_digest(self.suite, &self.kuid, &input);

        let mut payload = Vec::with_capacity(8 + authcode.len());
        payload.extend_from_slice(&[0, 0, 0, 0]);
        payload.extend_from_slice(&self.bmc_id.to_le_bytes());
        payload.extend_from_slice(&authcode);

        let packet = self.build_plain_packet(PAYLOAD_RAKP_3, &payload);
        let response = self.send_and_receive(&packet, PAYLOAD_RAKP_4, None)?;
        let body = response.payload;
        let authcode_len = self.suite.authcode_len();
        if body.len() < 2 {
            return Err(DecfanError::Protocol(
                "RAKP 4 message is too short".to_string(),
            ));
        }
        let rc = body[1];
        if rc != 0 {
            return Err(DecfanError::Auth(format!(
                "RAKP 4 failed: {} (0x{rc:02x})",
                rakp_status_name(rc)
            )));
        }
        if body.len() < 8 + authcode_len {
            return Err(DecfanError::Protocol(
                "RAKP 4 message is truncated".to_string(),
            ));
        }
        if le_u32(&body[4..8]) != self.console_id {
            return Err(DecfanError::Protocol(
                "RAKP 4 message contains an unexpected console session id".to_string(),
            ));
        }

        let mut input = Vec::with_capacity(36);
        input.extend_from_slice(&self.console_rand);
        input.extend_from_slice(&self.bmc_id.to_le_bytes());
        input.extend_from_slice(&self.guid);
        let expected = hmac_digest(self.suite, &self.sik, &input);
        if !constant_time_eq(&expected[..authcode_len], &body[8..8 + authcode_len]) {
            return Err(DecfanError::Auth(
                "RAKP 4 integrity check failed: the BMC could not prove knowledge of the password"
                    .to_string(),
            ));
        }
        Ok(())
    }

    /// Execute a raw IPMI command and return its completion code and data.
    /// Timeouts and `0xcf` (duplicate request) responses are retried.
    ///
    /// # Errors
    /// Returns [`DecfanError::Protocol`] if the session is not active or a
    /// response is malformed, [`DecfanError::Timeout`] if retries are
    /// exhausted, or an I/O error on the UDP socket.
    pub fn command(&mut self, netfn: u8, cmd: u8, data: &[u8]) -> Result<IpmiReply> {
        if !self.active || self.closed {
            return Err(DecfanError::Protocol(
                "IPMI session is not active".to_string(),
            ));
        }
        let mut last_err = None;
        for _ in 0..=self.retries {
            let rq_seq = self.rq_seq;
            self.rq_seq = (self.rq_seq + 1) & 0x3f;
            if self.rq_seq == 0 {
                self.rq_seq = 1;
            }
            let packet = self.build_active_packet(netfn, cmd, data, rq_seq)?;
            let response = match self.send_and_receive(&packet, PAYLOAD_IPMI, Some(self.console_id))
            {
                Ok(response) => response,
                Err(err @ DecfanError::Timeout) => {
                    last_err = Some(err);
                    continue;
                }
                Err(other) => return Err(other),
            };
            let reply = self.parse_active_payload(&response.raw, rq_seq, cmd)?;
            if reply.ccode == 0xcf {
                last_err = Some(DecfanError::Ipmi(
                    "BMC reported a duplicate request (0xcf)".to_string(),
                ));
                continue;
            }
            return Ok(reply);
        }
        Err(last_err.unwrap_or(DecfanError::Timeout))
    }

    /// Execute a command and turn a non-zero completion code into an error.
    ///
    /// # Errors
    /// Returns [`DecfanError::Completion`] if the BMC replies with a non-zero
    /// completion code, or any error from [`Self::command`].
    pub fn command_ok(&mut self, netfn: u8, cmd: u8, data: &[u8]) -> Result<Vec<u8>> {
        let reply = self.command(netfn, cmd, data)?;
        if reply.ccode != 0 {
            return Err(DecfanError::Completion {
                command: cmd,
                code: reply.ccode,
                name: completion_code_name(reply.ccode),
            });
        }
        Ok(reply.data)
    }

    /// Close the session (best effort). Called automatically on drop.
    pub fn close(&mut self) {
        if self.active && !self.closed {
            let bmc_id = self.bmc_id.to_le_bytes();
            let saved_retries = self.retries;
            self.retries = 0;
            let _ = self.command(NETFN_APP, CMD_CLOSE_SESSION, &bmc_id);
            self.retries = saved_retries;
        }
        self.closed = true;
        self.active = false;
    }

    fn build_plain_packet(&mut self, payload_type: u8, payload: &[u8]) -> Vec<u8> {
        let packet = build_rmcp_packet(payload_type, 0, 0, payload);
        self.advance_out_seq();
        packet
    }

    fn advance_out_seq(&mut self) {
        self.out_seq = self.out_seq.wrapping_add(1);
        if self.out_seq == 0 {
            self.out_seq = 1;
        }
    }

    fn build_active_packet(
        &mut self,
        netfn: u8,
        cmd: u8,
        data: &[u8],
        rq_seq: u8,
    ) -> Result<Vec<u8>> {
        let mut plain = Vec::with_capacity(8 + data.len());
        plain.push(IPMI_BMC_ADDRESS);
        plain.push(netfn << 2);
        plain.push(0);
        plain.push(IPMI_REMOTE_SOFTWARE_ID);
        plain.push((rq_seq & 0x3f) << 2);
        plain.push(cmd);
        plain.extend_from_slice(data);
        plain[2] = checksum(&plain[..2]);
        let csum2 = checksum(&plain[3..]);
        plain.push(csum2);

        let encrypted = encrypt_payload(&self.k2, &plain);
        let payload_len = u16::try_from(encrypted.len())
            .map_err(|_| DecfanError::Protocol("IPMI payload is too large".to_string()))?;

        let mut packet = Vec::with_capacity(16 + encrypted.len() + 40);
        packet.extend_from_slice(&RMCP_HEADER);
        packet.push(AUTH_TYPE_RMCP_PLUS);
        packet.push(PAYLOAD_IPMI | FLAG_ENCRYPTED | FLAG_AUTHENTICATED);
        packet.extend_from_slice(&self.bmc_id.to_le_bytes());
        packet.extend_from_slice(&self.out_seq.to_le_bytes());
        packet.extend_from_slice(&payload_len.to_le_bytes());
        packet.extend_from_slice(&encrypted);
        self.advance_out_seq();

        // Integrity trailer: pad to a 4-byte boundary counted from AuthType.
        let length_before_authcode = 12 + encrypted.len() + 2;
        let pad_len = (4 - (length_before_authcode % 4)) % 4;
        packet.resize(packet.len() + pad_len, 0xff);
        #[allow(clippy::cast_possible_truncation)]
        packet.push(pad_len as u8);
        packet.push(0x07); // next header: IPMI
        let auth = hmac_digest(self.suite, &self.k1, &packet[4..]);
        packet.extend_from_slice(&auth[..self.suite.authcode_len()]);
        Ok(packet)
    }

    fn parse_active_payload(&self, packet: &[u8], rq_seq: u8, cmd: u8) -> Result<IpmiReply> {
        let authcode_len = self.suite.authcode_len();
        if packet.len() < 16 + 2 + authcode_len {
            return Err(DecfanError::Protocol(
                "RMCP+ response is too short".to_string(),
            ));
        }
        if packet[..4] != RMCP_HEADER || packet[4] != AUTH_TYPE_RMCP_PLUS {
            return Err(DecfanError::Protocol(
                "response is not an RMCP+ packet".to_string(),
            ));
        }
        let payload_type = packet[5];
        if payload_type & 0x3f != PAYLOAD_IPMI
            || payload_type & (FLAG_ENCRYPTED | FLAG_AUTHENTICATED)
                != (FLAG_ENCRYPTED | FLAG_AUTHENTICATED)
        {
            return Err(DecfanError::Protocol(
                "response is not an encrypted and authenticated IPMI payload".to_string(),
            ));
        }
        if le_u32(&packet[6..10]) != self.console_id {
            return Err(DecfanError::Protocol(
                "response contains an unexpected console session id".to_string(),
            ));
        }
        let msglen = usize::from(le_u16(&packet[14..16]));
        let payload_end = 16 + msglen;
        if payload_end + 2 + authcode_len > packet.len() {
            return Err(DecfanError::Protocol(
                "RMCP+ response payload length exceeds packet size".to_string(),
            ));
        }
        let auth_start = packet.len() - authcode_len;
        let trailer = &packet[payload_end..auth_start];
        if trailer.len() < 2 {
            return Err(DecfanError::Protocol(
                "RMCP+ response is missing its integrity trailer".to_string(),
            ));
        }
        let pad_len = usize::from(trailer[trailer.len() - 2]);
        if trailer.len() != pad_len + 2 || trailer.last().copied() != Some(0x07) {
            return Err(DecfanError::Protocol(
                "RMCP+ response has a malformed integrity trailer".to_string(),
            ));
        }
        if !trailer[..pad_len].iter().all(|byte| *byte == 0xff) {
            return Err(DecfanError::Protocol(
                "RMCP+ response has invalid integrity padding".to_string(),
            ));
        }
        let expected = hmac_digest(self.suite, &self.k1, &packet[4..auth_start]);
        if !constant_time_eq(&expected[..authcode_len], &packet[auth_start..]) {
            return Err(DecfanError::Protocol(
                "RMCP+ response integrity check failed".to_string(),
            ));
        }

        let plain =
            decrypt_payload(&self.k2, &packet[16..payload_end]).map_err(DecfanError::Protocol)?;
        // Header + completion code + trailing IPMI message checksum.
        if plain.len() < 8 {
            return Err(DecfanError::Protocol(
                "IPMI response is too short".to_string(),
            ));
        }
        if checksum(&plain[..3]) != 0 || checksum(&plain[3..]) != 0 {
            return Err(DecfanError::Protocol(
                "IPMI response checksum mismatch".to_string(),
            ));
        }
        let response_seq = plain[4] >> 2;
        let response_cmd = plain[5];
        if response_seq != rq_seq || response_cmd != cmd {
            return Err(DecfanError::Protocol(format!(
                "IPMI response does not match request (seq {response_seq}/{rq_seq}, cmd 0x{response_cmd:02x}/0x{cmd:02x})"
            )));
        }
        Ok(IpmiReply {
            ccode: plain[6],
            // Strip the trailing IPMI message checksum; it is not part of the
            // command response data.
            data: plain[7..plain.len() - 1].to_vec(),
        })
    }

    /// Send a packet and wait for a response of the expected payload type.
    fn send_and_receive(
        &self,
        packet: &[u8],
        expected_type: u8,
        expected_session_id: Option<u32>,
    ) -> Result<ReceivedPacket> {
        self.socket.send(packet)?;
        let deadline = Instant::now() + self.timeout;
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Err(DecfanError::Timeout);
            }
            let remaining = deadline.saturating_duration_since(now);
            let wait = remaining.min(Duration::from_millis(250));
            self.socket.set_read_timeout(Some(wait))?;
            let mut buf = [0u8; 2048];
            match self.socket.recv(&mut buf) {
                Ok(len) => {
                    let data = &buf[..len];
                    if let Some(received) =
                        parse_rmcp_response(data, expected_type, expected_session_id)
                    {
                        return Ok(received);
                    }
                }
                Err(err)
                    if matches!(
                        err.kind(),
                        ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::ConnectionReset
                    ) =>
                {
                    if err.kind() == ErrorKind::ConnectionReset {
                        return Err(DecfanError::Timeout);
                    }
                }
                Err(err) => return Err(DecfanError::Io(err)),
            }
        }
    }
}

impl Drop for IpmiSession {
    fn drop(&mut self) {
        self.close();
    }
}

struct ReceivedPacket {
    /// Full UDP datagram, needed for verifying active-message integrity.
    raw: Vec<u8>,
    payload: Vec<u8>,
}

fn parse_rmcp_response(
    data: &[u8],
    expected_type: u8,
    expected_session_id: Option<u32>,
) -> Option<ReceivedPacket> {
    if data.len() < 18 || data[..4] != RMCP_HEADER || data[4] != AUTH_TYPE_RMCP_PLUS {
        return None;
    }
    if data[5] & 0x3f != expected_type {
        return None;
    }
    if let Some(expected) = expected_session_id
        && le_u32(&data[6..10]) != expected
    {
        return None;
    }
    let msglen = usize::from(le_u16(&data[14..16]));
    if 16 + msglen > data.len() {
        return None;
    }
    Some(ReceivedPacket {
        raw: data.to_vec(),
        payload: data[16..16 + msglen].to_vec(),
    })
}

fn build_rmcp_packet(payload_type: u8, session_id: u32, seq: u32, payload: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(16 + payload.len());
    packet.extend_from_slice(&RMCP_HEADER);
    packet.push(AUTH_TYPE_RMCP_PLUS);
    packet.push(payload_type);
    packet.extend_from_slice(&session_id.to_le_bytes());
    packet.extend_from_slice(&seq.to_le_bytes());
    #[allow(clippy::cast_possible_truncation)]
    packet.extend_from_slice(&(payload.len() as u16).to_le_bytes());
    packet.extend_from_slice(payload);
    packet
}

fn checksum(bytes: &[u8]) -> u8 {
    let sum = bytes.iter().fold(0u8, |acc, byte| acc.wrapping_add(*byte));
    (!sum).wrapping_add(1)
}

fn le_u16(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn le_u32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn rakp_status_name(code: u8) -> &'static str {
    match code {
        0x00 => "no errors",
        0x01 => "insufficient resources",
        0x02 => "invalid session id",
        0x03 => "invalid payload type",
        0x04 => "invalid auth algorithm",
        0x05 => "invalid integrity algorithm",
        0x06 => "no matching auth payload",
        0x07 => "no matching integrity payload",
        0x08 => "inactive session id",
        0x09 => "invalid role",
        0x0a => "unauthorized role or privilege level requested",
        0x0b => "insufficient resources to create session",
        0x0c => "invalid name",
        0x0d => "invalid confidentiality algorithm",
        0x0e => "no cipher suite match with proposed security algorithms",
        0x0f => "illegal or unrecognized parameter",
        _ => "unknown RAKP status",
    }
}

// Keep unused constant warning-free for documentation purposes.
#[allow(dead_code)]
const _OPEN_SESSION_RESPONSE_ALG_OFFSETS: (usize, usize, usize) = (16, 24, 32);
#[allow(dead_code)]
const _SET_PRIVILEGE_COMMAND: u8 = CMD_SET_SESSION_PRIVILEGE;
#[allow(dead_code)]
const _CLOSE_SESSION_COMMAND: u8 = CMD_CLOSE_SESSION;
#[allow(dead_code)]
const _ADMIN: u8 = PRIVILEGE_ADMIN;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_makes_sum_zero() {
        for bytes in [&[0x20u8, 0x18][..], &[0x81, 0x04, 0x30][..], &[0xff; 5][..]] {
            let mut with_sum = bytes.to_vec();
            with_sum.push(checksum(bytes));
            assert_eq!(checksum(&with_sum), 0);
        }
    }

    #[test]
    fn rmcp_packet_layout() {
        let packet = build_rmcp_packet(0x12, 0, 0, &[1, 2, 3]);
        assert_eq!(&packet[..4], &RMCP_HEADER);
        assert_eq!(packet[4], 0x06);
        assert_eq!(packet[5], 0x12);
        assert_eq!(&packet[14..16], &[3, 0]);
        assert_eq!(&packet[16..], &[1, 2, 3]);
    }
}
