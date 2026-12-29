//! Configuration file handling, environment overrides and password resolution.
//!
//! File locations:
//! - Windows: `%APPDATA%\decfan\config.toml`
//! - Linux: `$XDG_CONFIG_HOME/decfan/config.toml` or `~/.config/decfan/config.toml`
//!
//! Precedence for non-secret values: CLI flags > `DECFAN_*` environment >
//! config file. Password precedence: `DECFAN_PASSWORD` > interactive prompt
//! (no echo, empty answer falls back to saved password) > saved password.

use std::fmt;
use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{DecfanError, Result};
use crate::i18n::{Lang, pick};
use crate::ipmi::{CipherSuite, IpmiClient};

/// Persisted configuration. All fields are optional so unknown/absent values
/// simply fall back to environment variables or defaults.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FileConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cipher_suite: Option<u8>,
}

/// Command-line overrides for global options.
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    pub host: Option<String>,
    pub user: Option<String>,
    pub cipher_suite: Option<u8>,
    pub lang: Option<String>,
}

/// Fully resolved settings needed to talk to a BMC.
#[derive(Clone)]
pub struct ResolvedConfig {
    pub host: String,
    /// UDP port of the BMC's IPMI-over-LAN endpoint (623 in normal use;
    /// overridable for tests).
    pub port: u16,
    pub username: String,
    pub password: String,
    pub cipher_suite: CipherSuite,
    pub lang: Lang,
}

impl fmt::Debug for ResolvedConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResolvedConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("username", &self.username)
            .field("password", &"<redacted>")
            .field("cipher_suite", &self.cipher_suite)
            .field("lang", &self.lang)
            .finish()
    }
}

impl ResolvedConfig {
    /// Build an IPMI client from the resolved settings (UDP port 623).
    #[must_use]
    pub fn client(&self) -> IpmiClient {
        IpmiClient::new(
            self.host.clone(),
            self.port,
            self.username.clone(),
            self.password.clone(),
            self.cipher_suite,
        )
    }
}

/// Non-secret configuration summary used by `config show`.
#[derive(Debug, Clone)]
pub struct ConfigSummary {
    pub path: PathBuf,
    pub exists: bool,
    pub host: Option<String>,
    pub username: Option<String>,
    pub cipher_suite: u8,
    pub lang: Lang,
    pub password_saved: bool,
    pub password_env: bool,
}

/// Platform-specific configuration file path.
///
/// # Errors
/// Returns [`DecfanError::Config`] if the home/config directory cannot be
/// determined from the environment.
pub fn config_path() -> Result<PathBuf> {
    if cfg!(windows) {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(|home| PathBuf::from(home).join("AppData").join("Roaming"))
            })
            .ok_or_else(|| {
                DecfanError::Config(
                    "cannot determine the configuration directory (APPDATA is not set)".to_string(),
                )
            })?;
        Ok(base.join("decfan").join("config.toml"))
    } else {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .ok_or_else(|| {
                DecfanError::Config(
                    "cannot determine the configuration directory (HOME is not set)".to_string(),
                )
            })?;
        Ok(base.join("decfan").join("config.toml"))
    }
}

/// Load the configuration file, returning defaults if it does not exist.
///
/// # Errors
/// Returns [`DecfanError::Config`] if the path cannot be determined, the file
/// cannot be read, or its TOML content is invalid.
pub fn load_file() -> Result<FileConfig> {
    let path = config_path()?;
    load_file_from(&path)
}

fn load_file_from(path: &Path) -> Result<FileConfig> {
    match fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text)
            .map_err(|err| DecfanError::Config(format!("cannot parse {}: {err}", path.display()))),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(FileConfig::default()),
        Err(err) => Err(DecfanError::Config(format!(
            "cannot read {}: {err}",
            path.display()
        ))),
    }
}

/// Persist the configuration file. On Unix the file is created with mode 0600
/// and existing permissions are tightened to 0600 as well.
///
/// # Errors
/// Returns [`DecfanError::Config`] or an I/O error if the directory or file
/// cannot be written.
pub fn save_file(config: &FileConfig) -> Result<PathBuf> {
    let path = config_path()?;
    save_file_to(&path, config)?;
    Ok(path)
}

fn save_file_to(path: &Path, config: &FileConfig) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| DecfanError::Config("invalid configuration path".to_string()))?;
    fs::create_dir_all(parent)?;

    let text = toml::to_string_pretty(config)
        .map_err(|err| DecfanError::Config(format!("cannot serialize configuration: {err}")))?;

    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    {
        fs::write(path, text.as_bytes())?;
    }
    Ok(())
}

fn env_nonempty(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn parse_cipher(value: &str, lang: Lang) -> Result<CipherSuite> {
    let parsed = value.trim().parse::<u8>().ok();
    parsed.and_then(CipherSuite::from_u8).ok_or_else(|| {
        DecfanError::InvalidInput(match lang {
            Lang::Zh => format!("无效的加密套件 {value:?}，仅支持 3 或 17"),
            Lang::En => format!("invalid cipher suite {value:?}; only 3 or 17 are supported"),
        })
    })
}

fn effective_lang(overrides: &Overrides) -> Lang {
    if let Some(lang) = overrides.lang.as_deref() {
        return Lang::resolve(Some(lang));
    }
    if let Some(lang) = env_nonempty("DECFAN_LANG") {
        return Lang::resolve(Some(&lang));
    }
    Lang::resolve(None)
}

/// Resolve the UI language from overrides, `DECFAN_LANG` or the system locale.
#[must_use]
pub fn detect_lang(overrides: &Overrides) -> Lang {
    effective_lang(overrides)
}

struct CommonConfig {
    host: String,
    username: String,
    cipher_suite: CipherSuite,
    lang: Lang,
}

fn resolve_common(overrides: &Overrides, file: &FileConfig) -> Result<CommonConfig> {
    let lang = effective_lang(overrides);
    let host = overrides
        .host
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| env_nonempty("DECFAN_HOST"))
        .or_else(|| file.host.clone().filter(|value| !value.trim().is_empty()))
        .ok_or_else(|| {
            DecfanError::Config(pick(lang,
                "未配置 BMC 主机地址：请设置 DECFAN_HOST、传入 --host，或运行 `decfan config set --host <IP>`",
                "BMC host is not configured: set DECFAN_HOST, pass --host, or run `decfan config set --host <IP>`",
            ).to_string())
        })?;
    let username = overrides
        .user
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| env_nonempty("DECFAN_USER"))
        .or_else(|| file.username.clone().filter(|value| !value.trim().is_empty()))
        .ok_or_else(|| {
            DecfanError::Config(pick(lang,
                "未配置 IPMI 用户名：请设置 DECFAN_USER、传入 --user，或运行 `decfan config set --user <用户名>`",
                "IPMI username is not configured: set DECFAN_USER, pass --user, or run `decfan config set --user <name>`",
            ).to_string())
        })?;
    let cipher_suite = if let Some(value) = overrides.cipher_suite {
        CipherSuite::from_u8(value).ok_or_else(|| {
            DecfanError::InvalidInput(
                pick(
                    lang,
                    "无效的加密套件，仅支持 3 或 17",
                    "invalid cipher suite; only 3 or 17 are supported",
                )
                .to_string(),
            )
        })?
    } else if let Some(value) = env_nonempty("DECFAN_CIPHER_SUITE") {
        parse_cipher(&value, lang)?
    } else if let Some(value) = file.cipher_suite {
        CipherSuite::from_u8(value).ok_or_else(|| {
            DecfanError::Config(
                pick(
                    lang,
                    "配置文件中的 cipher_suite 无效，仅支持 3 或 17",
                    "invalid cipher_suite in config file; only 3 or 17 are supported",
                )
                .to_string(),
            )
        })?
    } else {
        CipherSuite::Suite3
    };
    Ok(CommonConfig {
        host,
        username,
        cipher_suite,
        lang,
    })
}

/// Resolve all settings including the password. `allow_prompt` should be true
/// for interactive CLI commands and false for the web server.
///
/// # Errors
/// Returns [`DecfanError::Config`] or [`DecfanError::InvalidInput`] if a
/// required setting is missing or invalid, or if no password is available.
pub fn resolve(overrides: &Overrides, allow_prompt: bool) -> Result<ResolvedConfig> {
    let file = load_file()?;
    let common = resolve_common(overrides, &file)?;
    let lang = common.lang;

    let password = if let Ok(value) = std::env::var("DECFAN_PASSWORD") {
        if value.is_empty() {
            return Err(DecfanError::Config(
                pick(
                    lang,
                    "环境变量 DECFAN_PASSWORD 为空",
                    "environment variable DECFAN_PASSWORD is empty",
                )
                .to_string(),
            ));
        }
        value
    } else {
        let saved = file.password.clone().filter(|value| !value.is_empty());
        let mut chosen = None;
        if allow_prompt && std::io::stdin().is_terminal() {
            let prompt = if saved.is_some() {
                pick(
                    lang,
                    "IPMI 密码（输入为空则使用已保存的密码）：",
                    "IPMI password (leave empty to use the saved password): ",
                )
            } else {
                pick(lang, "IPMI 密码：", "IPMI password: ")
            };
            let entered = rpassword::prompt_password(prompt)
                .map_err(|err| DecfanError::Config(format!("cannot read password: {err}")))?;
            if !entered.is_empty() {
                chosen = Some(entered);
            }
        }
        chosen.or(saved).ok_or_else(|| {
            DecfanError::Config(pick(lang,
                "未提供 IPMI 密码：请设置 DECFAN_PASSWORD、在终端中输入，或用 `decfan config set --save-password` 保存密码",
                "no IPMI password available: set DECFAN_PASSWORD, run in an interactive terminal, or save one with `decfan config set --save-password`",
            ).to_string())
        })?
    };

    Ok(ResolvedConfig {
        host: common.host,
        port: 623,
        username: common.username,
        password,
        cipher_suite: common.cipher_suite,
        lang,
    })
}

/// Build a non-secret summary for `config show`.
///
/// # Errors
/// Returns [`DecfanError::Config`] if the configuration path cannot be
/// determined, the file is unreadable, or the configured cipher suite is
/// invalid.
pub fn summary(overrides: &Overrides) -> Result<ConfigSummary> {
    let path = config_path()?;
    let exists = path.exists();
    let file = load_file_from(&path)?;
    let lang = effective_lang(overrides);
    let host = overrides
        .host
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| env_nonempty("DECFAN_HOST"))
        .or_else(|| file.host.clone().filter(|value| !value.trim().is_empty()));
    let username = overrides
        .user
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| env_nonempty("DECFAN_USER"))
        .or_else(|| {
            file.username
                .clone()
                .filter(|value| !value.trim().is_empty())
        });
    let cipher_suite = if let Some(value) = overrides.cipher_suite {
        CipherSuite::from_u8(value)
    } else if let Some(value) = env_nonempty("DECFAN_CIPHER_SUITE") {
        Some(parse_cipher(&value, lang)?)
    } else if let Some(value) = file.cipher_suite {
        CipherSuite::from_u8(value)
    } else {
        Some(CipherSuite::Suite3)
    }
    .ok_or_else(|| {
        DecfanError::Config(
            pick(
                lang,
                "无效的加密套件，仅支持 3 或 17",
                "invalid cipher suite; only 3 or 17 are supported",
            )
            .to_string(),
        )
    })?;
    Ok(ConfigSummary {
        path,
        exists,
        host,
        username,
        cipher_suite: cipher_suite.id(),
        lang,
        password_saved: file
            .password
            .as_deref()
            .is_some_and(|value| !value.is_empty()),
        password_env: std::env::var_os("DECFAN_PASSWORD").is_some_and(|value| !value.is_empty()),
    })
}

/// Parse the legacy `config.ini` used by the original Windows application.
/// Only `[ipmi] ip` and `user` are extracted; any stored password is ignored.
///
/// # Errors
/// Returns [`DecfanError::Config`] if the file cannot be read.
pub fn parse_legacy_ini(path: &Path) -> Result<(Option<String>, Option<String>)> {
    let bytes = fs::read(path)
        .map_err(|err| DecfanError::Config(format!("cannot read {}: {err}", path.display())))?;
    let text = String::from_utf8_lossy(&bytes);
    let mut in_ipmi = false;
    let mut host = None;
    let mut user = None;
    for raw_line in text.lines() {
        let line = raw_line.trim().trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let section = line[1..line.len() - 1].trim();
            in_ipmi = section.eq_ignore_ascii_case("ipmi");
            continue;
        }
        if !in_ipmi {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            match key.trim().to_ascii_lowercase().as_str() {
                "ip" | "host" => host = Some(value.to_string()),
                "user" | "username" => user = Some(value.to_string()),
                _ => {}
            }
        }
    }
    Ok((host, user))
}

/// Prompt for a password without echo, or read `DECFAN_PASSWORD`.
///
/// # Errors
/// Returns [`DecfanError::Config`] if `DECFAN_PASSWORD` is empty, no
/// interactive terminal is available, or the password is empty.
pub fn password_for_saving(lang: Lang) -> Result<String> {
    if let Ok(value) = std::env::var("DECFAN_PASSWORD") {
        if value.is_empty() {
            return Err(DecfanError::Config(
                pick(
                    lang,
                    "环境变量 DECFAN_PASSWORD 为空",
                    "environment variable DECFAN_PASSWORD is empty",
                )
                .to_string(),
            ));
        }
        return Ok(value);
    }
    if !std::io::stdin().is_terminal() {
        return Err(DecfanError::Config(pick(lang,
            "无法交互输入密码：请设置 DECFAN_PASSWORD 或在终端中运行",
            "cannot prompt for a password: set DECFAN_PASSWORD or run in an interactive terminal",
        ).to_string()));
    }
    let entered = rpassword::prompt_password(pick(
        lang,
        "要保存的 IPMI 密码：",
        "IPMI password to save: ",
    ))
    .map_err(|err| DecfanError::Config(format!("cannot read password: {err}")))?;
    if entered.is_empty() {
        return Err(DecfanError::Config(
            pick(lang, "密码不能为空", "password must not be empty").to_string(),
        ));
    }
    Ok(entered)
}

/// Validate and convert a cipher suite argument.
///
/// # Errors
/// Returns [`DecfanError::InvalidInput`] unless `value` is 3 or 17.
pub fn parse_cipher_arg(value: u8, lang: Lang) -> Result<CipherSuite> {
    CipherSuite::from_u8(value).ok_or_else(|| {
        DecfanError::InvalidInput(
            pick(
                lang,
                "无效的加密套件，仅支持 3 或 17",
                "invalid cipher suite; only 3 or 17 are supported",
            )
            .to_string(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_ini_but_ignores_password() {
        let dir = std::env::temp_dir().join("decfan-test-ini");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.ini");
        fs::write(
            &path,
            "[ipmi]\r\nip=192.168.1.100\r\nuser=root\r\npassword=secret\r\n[other]\r\nip=1.2.3.4\r\n",
        )
        .unwrap();
        let (host, user) = parse_legacy_ini(&path).unwrap();
        assert_eq!(host.as_deref(), Some("192.168.1.100"));
        assert_eq!(user.as_deref(), Some("root"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_roundtrip_omits_unset_fields() {
        let dir = std::env::temp_dir().join("decfan-test-config");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let config = FileConfig {
            host: Some("10.0.0.5".to_string()),
            username: Some("root".to_string()),
            password: None,
            cipher_suite: Some(17),
        };
        save_file_to(&path, &config).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("password"));
        let loaded = load_file_from(&path).unwrap();
        assert_eq!(loaded.host.as_deref(), Some("10.0.0.5"));
        assert_eq!(loaded.username.as_deref(), Some("root"));
        assert_eq!(loaded.cipher_suite, Some(17));
        assert!(loaded.password.is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
