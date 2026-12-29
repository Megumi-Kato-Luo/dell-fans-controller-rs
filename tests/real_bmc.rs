//! Optional tests against real BMC hardware. They are ignored by default so
//! `cargo test` never touches a live server.
//!
//! Read-only validation (handshake, device ID, sensors):
//!
//! ```text
//! DECFAN_HOST=192.168.1.100 DECFAN_USER=root DECFAN_PASSWORD=... \
//!   cargo test --test real_bmc -- --ignored --nocapture real_bmc_read_only
//! ```
//!
//! Write validation (sets all fans to 45%, then 50% on `Fan_3`, and always restores
//! automatic mode through the RAII guard):
//!
//! ```text
//! DECFAN_WRITE_TEST=1 DECFAN_HOST=... DECFAN_USER=... DECFAN_PASSWORD=... \
//!   cargo test --test real_bmc -- --ignored --nocapture --test-threads 1 real_bmc_write_cycle
//! ```
//!
//! Credentials come from the environment only and are never printed.

use std::time::Duration;

use decfan::bmc::{self, AutoModeGuard};
use decfan::ipmi::{CipherSuite, IpmiClient};
use decfan::sdr::SensorReading;

fn env_required(name: &str) -> String {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => value,
        _ => panic!("environment variable {name} must be set for real BMC tests"),
    }
}

fn client_from_env() -> IpmiClient {
    let host = env_required("DECFAN_HOST");
    let user = env_required("DECFAN_USER");
    let password = env_required("DECFAN_PASSWORD");
    let suite = match std::env::var("DECFAN_CIPHER_SUITE").as_deref() {
        Ok("17") => CipherSuite::Suite17,
        _ => CipherSuite::Suite3,
    };
    IpmiClient::new(host, 623, user, password, suite)
        .with_timeout(Duration::from_secs(3))
        .with_retries(2)
}

fn print_sensors(sensors: &[SensorReading]) {
    println!(
        "{:<24} {:>10} {:<10} {:<6} {:>10} {:>10} {:>10} {:>10}",
        "Sensor", "Reading", "Unit", "Status", "FaultLow", "WarnLow", "WarnHigh", "FaultHigh"
    );
    for sensor in sensors {
        println!(
            "{:<24} {:>10} {:<10} {:<6} {:>10} {:>10} {:>10} {:>10}",
            sensor.name,
            sensor.reading,
            sensor.unit,
            sensor.status,
            sensor.lower_critical,
            sensor.lower_non_critical,
            sensor.upper_non_critical,
            sensor.upper_critical
        );
    }
}

#[test]
#[ignore = "requires a real BMC: set DECFAN_HOST, DECFAN_USER and DECFAN_PASSWORD"]
fn real_bmc_read_only() {
    let client = client_from_env();
    println!("client: {client:?}");
    println!("cipher suite: {}", client.cipher_suite().id());

    let mut session = client.session().expect("RMCP+ handshake failed");
    let device = session
        .command_ok(0x06, 0x01, &[])
        .expect("Get Device ID failed");
    println!("Get Device ID raw response: {device:02x?}");
    session.close();

    let sensors = bmc::fetch_sensors(&client).expect("sensor read failed");
    print_sensors(&sensors);
    assert!(
        !sensors.is_empty(),
        "the BMC returned no Temp/RPM/Voltage/Current sensors"
    );
    println!("Read-only validation passed.");
}

#[test]
#[ignore = "requires DECFAN_WRITE_TEST=1 and a real BMC: set DECFAN_HOST, DECFAN_USER and DECFAN_PASSWORD"]
fn real_bmc_write_cycle() {
    assert_eq!(
        std::env::var("DECFAN_WRITE_TEST").as_deref(),
        Ok("1"),
        "refusing to change fan speeds without DECFAN_WRITE_TEST=1"
    );
    let client = client_from_env();

    // From this point on, dropping the guard (normal return or panic) sends
    // the "restore automatic fan control" command.
    let guard = AutoModeGuard::new(client.clone());

    println!("Setting all fans to 45%...");
    let percent = bmc::set_all_fans(&client, 45).expect("set all fans failed");
    println!("  applied {percent}%");
    std::thread::sleep(Duration::from_secs(3));
    let sensors = bmc::fetch_sensors(&client).expect("sensor read failed");
    for sensor in sensors
        .iter()
        .filter(|sensor| sensor.unit == "RPM" || sensor.name.contains("RPM"))
    {
        println!("  {} = {} {}", sensor.name, sensor.reading, sensor.unit);
    }

    println!("Setting Fan_3 (index 2) to 50%...");
    let (fan, percent) = bmc::set_single_fan(&client, 2, 50).expect("set single fan failed");
    println!("  Fan_{} (index {fan}) = {percent}%", u16::from(fan) + 1);
    std::thread::sleep(Duration::from_secs(2));
    let sensors = bmc::fetch_sensors(&client).expect("sensor read failed");
    for sensor in sensors
        .iter()
        .filter(|sensor| sensor.unit == "RPM" || sensor.name.contains("RPM"))
    {
        println!("  {} = {} {}", sensor.name, sensor.reading, sensor.unit);
    }

    println!("Restoring automatic mode via the RAII guard...");
    drop(guard);

    // If the guard's best-effort reset failed, this call will surface it.
    bmc::reset_fans_to_auto(&client).expect("explicit restore of automatic mode failed");
    println!("Automatic mode restored. Write validation passed.");
}
