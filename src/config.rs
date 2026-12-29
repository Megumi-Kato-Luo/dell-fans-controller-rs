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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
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
    if let Ok(file) = load_file() {
        if let Some(lang) = file.lang.as_deref() {
            return Lang::resolve(Some(lang));
        }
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

/// Input for [`Settings::update`], typically filled from the web settings form.
#[derive(Debug, Clone, Default)]
pub struct SettingsUpdate {
    pub host: String,
    pub username: String,
    pub cipher_suite: u8,
    pub password: Option<String>,
    pub save_password: bool,
}

/// Non-secret snapshot of the effective runtime settings for the web UI.
#[allow(clippy::struct_excessive_bools)] // flat JSON DTO for the settings form
#[derive(Debug, Clone, Serialize)]
pub struct SettingsView {
    pub host: Option<String>,
    pub username: Option<String>,
    pub cipher_suite: u8,
    pub lang: &'static str,
    pub has_password: bool,
    pub password_saved: bool,
    pub password_from_env: bool,
    pub host_pinned: bool,
    pub username_pinned: bool,
    pub cipher_suite_pinned: bool,
    pub configured: bool,
    pub config_path: Option<String>,
    pub load_error: Option<String>,
}

/// Mutable runtime configuration shared by the embedded web UI and the
/// desktop window.
///
/// Values from CLI flags or `DECFAN_*` environment variables are pinned: the
/// UI shows them read-only and saving never overwrites those fields in the
/// config file. Everything else lives in the config file and can be edited
/// from the UI.
#[derive(Debug, Clone)]
pub struct Settings {
    path: Option<PathBuf>,
    file: FileConfig,
    session_password: Option<String>,
    load_error: Option<String>,
    pin_host: Option<String>,
    pin_username: Option<String>,
    pin_password: Option<String>,
    pin_cipher_suite: Option<CipherSuite>,
    pin_lang: bool,
    lang: Lang,
    port: u16,
}

fn nonempty_trimmed(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

fn record_error(slot: &mut Option<String>, message: impl Into<String>) {
    let message = message.into();
    match slot {
        Some(existing) => {
            existing.push_str("; ");
            existing.push_str(&message);
        }
        None => *slot = Some(message),
    }
}

impl Settings {
    /// Build in-memory settings from an already resolved configuration (no
    /// file persistence). Used by tests and library embedders.
    #[must_use]
    pub fn from_resolved(config: ResolvedConfig) -> Self {
        let file = FileConfig {
            host: Some(config.host).filter(|value| !value.trim().is_empty()),
            username: Some(config.username).filter(|value| !value.trim().is_empty()),
            password: None,
            cipher_suite: Some(config.cipher_suite.id()),
            lang: Some(config.lang.code().to_string()),
        };
        Self {
            path: None,
            file,
            session_password: Some(config.password).filter(|value| !value.is_empty()),
            load_error: None,
            pin_host: None,
            pin_username: None,
            pin_password: None,
            pin_cipher_suite: None,
            pin_lang: false,
            lang: config.lang,
            port: config.port,
        }
    }

    /// Load runtime settings from the platform config file, applying CLI and
    /// environment overrides as pinned values.
    ///
    /// # Errors
    /// Returns [`DecfanError::InvalidInput`] if a cipher suite passed on the
    /// command line or through `DECFAN_CIPHER_SUITE` is invalid.
    pub fn load(overrides: &Overrides, port: u16) -> Result<Self> {
        match config_path() {
            Ok(path) => Self::load_from(&path, overrides, port),
            Err(err) => {
                let mut settings = Self::build(None, FileConfig::default(), overrides, port)?;
                settings.load_error = Some(err.to_string());
                Ok(settings)
            }
        }
    }

    /// Load runtime settings from an explicit config file path.
    ///
    /// # Errors
    /// Returns [`DecfanError::InvalidInput`] if a cipher suite passed on the
    /// command line or through `DECFAN_CIPHER_SUITE` is invalid.
    pub fn load_from(path: &Path, overrides: &Overrides, port: u16) -> Result<Self> {
        let (file, load_error) = match load_file_from(path) {
            Ok(file) => (file, None),
            Err(err) => (FileConfig::default(), Some(err.to_string())),
        };
        let mut settings = Self::build(Some(path.to_path_buf()), file, overrides, port)?;
        settings.load_error = load_error;
        Ok(settings)
    }

    fn build(
        path: Option<PathBuf>,
        mut file: FileConfig,
        overrides: &Overrides,
        port: u16,
    ) -> Result<Self> {
        let (lang, pin_lang) = if let Some(value) = overrides.lang.as_deref() {
            (Lang::resolve(Some(value)), true)
        } else if let Some(value) = env_nonempty("DECFAN_LANG") {
            (Lang::resolve(Some(&value)), true)
        } else if let Some(value) = file.lang.as_deref() {
            (Lang::resolve(Some(value)), false)
        } else {
            (Lang::system(), false)
        };
        let mut load_error = None;

        let pin_host = overrides
            .host
            .clone()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| env_nonempty("DECFAN_HOST"));
        let pin_username = overrides
            .user
            .clone()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| env_nonempty("DECFAN_USER"));
        let pin_password = match std::env::var("DECFAN_PASSWORD") {
            Ok(value) if !value.is_empty() => Some(value),
            Ok(_) => {
                record_error(&mut load_error, "DECFAN_PASSWORD is empty and was ignored");
                None
            }
            Err(_) => None,
        };
        let pin_cipher_suite = if let Some(value) = overrides.cipher_suite {
            Some(parse_cipher_arg(value, lang)?)
        } else if let Some(value) = env_nonempty("DECFAN_CIPHER_SUITE") {
            Some(parse_cipher(&value, lang)?)
        } else {
            None
        };

        if pin_cipher_suite.is_none() {
            if let Some(value) = file.cipher_suite {
                if CipherSuite::from_u8(value).is_none() {
                    record_error(
                        &mut load_error,
                        format!("invalid cipher_suite {value} in config file; using 3"),
                    );
                    file.cipher_suite = None;
                }
            }
        }

        Ok(Self {
            path,
            file,
            session_password: None,
            load_error,
            pin_host,
            pin_username,
            pin_password,
            pin_cipher_suite,
            pin_lang,
            lang,
            port,
        })
    }

    /// Effective BMC host (pinned CLI/env value or saved value).
    #[must_use]
    pub fn effective_host(&self) -> Option<String> {
        self.pin_host
            .clone()
            .or_else(|| nonempty_trimmed(self.file.host.as_deref()))
    }

    /// Effective IPMI user name (pinned CLI/env value or saved value).
    #[must_use]
    pub fn effective_username(&self) -> Option<String> {
        self.pin_username
            .clone()
            .or_else(|| nonempty_trimmed(self.file.username.as_deref()))
    }

    /// Effective password: `DECFAN_PASSWORD` > session password > saved password.
    #[must_use]
    pub fn effective_password(&self) -> Option<String> {
        self.pin_password
            .clone()
            .or_else(|| {
                self.session_password
                    .clone()
                    .filter(|value| !value.is_empty())
            })
            .or_else(|| self.file.password.clone().filter(|value| !value.is_empty()))
    }

    /// Effective cipher suite (pinned value, saved value, or suite 3).
    #[must_use]
    pub fn cipher_suite(&self) -> CipherSuite {
        self.pin_cipher_suite.unwrap_or_else(|| {
            self.file
                .cipher_suite
                .and_then(CipherSuite::from_u8)
                .unwrap_or_default()
        })
    }

    /// Current UI language.
    #[must_use]
    pub const fn lang(&self) -> Lang {
        self.lang
    }

    /// iDRAC web console URL for the effective host, if a host is configured.
    #[must_use]
    pub fn idrac_url(&self) -> Option<String> {
        self.effective_host()
            .map(|host| crate::open::idrac_url(&host))
    }

    /// Build an IPMI client from the current effective settings.
    ///
    /// # Errors
    /// Returns [`DecfanError::Config`] if host, user name or password is
    /// missing.
    pub fn client(&self) -> Result<IpmiClient> {
        let host = self.effective_host().ok_or_else(|| {
            DecfanError::Config(
                pick(
                    self.lang,
                    "未配置 BMC 主机地址：请在设置中填写，或设置 DECFAN_HOST",
                    "BMC host is not configured: fill it in Settings or set DECFAN_HOST",
                )
                .to_string(),
            )
        })?;
        let username = self.effective_username().ok_or_else(|| {
            DecfanError::Config(
                pick(
                    self.lang,
                    "未配置 IPMI 用户名：请在设置中填写，或设置 DECFAN_USER",
                    "IPMI username is not configured: fill it in Settings or set DECFAN_USER",
                )
                .to_string(),
            )
        })?;
        let password = self.effective_password().ok_or_else(|| {
            DecfanError::Config(
                pick(
                    self.lang,
                    "未提供 IPMI 密码：请在设置中填写，或设置 DECFAN_PASSWORD",
                    "no IPMI password available: enter it in Settings or set DECFAN_PASSWORD",
                )
                .to_string(),
            )
        })?;
        Ok(IpmiClient::new(
            host,
            self.port,
            username,
            password,
            self.cipher_suite(),
        ))
    }

    /// Non-secret snapshot for the UI.
    #[must_use]
    pub fn view(&self) -> SettingsView {
        let host = self.effective_host();
        let username = self.effective_username();
        let has_password = self.effective_password().is_some();
        SettingsView {
            configured: host.is_some() && username.is_some() && has_password,
            host,
            username,
            cipher_suite: self.cipher_suite().id(),
            lang: self.lang.code(),
            has_password,
            password_saved: self
                .file
                .password
                .as_deref()
                .is_some_and(|value| !value.is_empty()),
            password_from_env: self.pin_password.is_some(),
            host_pinned: self.pin_host.is_some(),
            username_pinned: self.pin_username.is_some(),
            cipher_suite_pinned: self.pin_cipher_suite.is_some(),
            config_path: self.path.as_ref().map(|path| path.display().to_string()),
            load_error: self.load_error.clone(),
        }
    }

    /// Validate, apply and persist an update coming from the settings form.
    ///
    /// Password rules when `DECFAN_PASSWORD` is not set:
    /// - non-empty password + `save_password`: store in the config file;
    /// - non-empty password without `save_password`: keep in memory for this
    ///   session only and remove any saved password;
    /// - empty password + `save_password`: keep the current effective password
    ///   and make sure it is stored in the config file (error if none exists);
    /// - empty password without `save_password`: keep using the current
    ///   effective password for this session only and remove any saved copy.
    ///
    /// # Errors
    /// Returns [`DecfanError::InvalidInput`] for invalid fields or a missing
    /// password when saving is requested, and [`DecfanError::Io`] /
    /// [`DecfanError::Config`] if the config file cannot be written.
    pub fn update(&mut self, update: &SettingsUpdate) -> Result<SettingsView> {
        let lang = self.lang;
        let host = update.host.trim();
        if host.is_empty() {
            return Err(DecfanError::InvalidInput(
                pick(lang, "主机地址不能为空", "host must not be empty").to_string(),
            ));
        }
        if host.chars().any(char::is_whitespace) {
            return Err(DecfanError::InvalidInput(
                pick(
                    lang,
                    "主机地址不能包含空白字符",
                    "host must not contain whitespace",
                )
                .to_string(),
            ));
        }
        let username = update.username.trim();
        if username.is_empty() {
            return Err(DecfanError::InvalidInput(
                pick(lang, "用户名不能为空", "user name must not be empty").to_string(),
            ));
        }
        if username.len() > 16 {
            return Err(DecfanError::InvalidInput(
                pick(
                    lang,
                    "IPMI 用户名不能超过 16 个字节",
                    "IPMI user name must be at most 16 bytes",
                )
                .to_string(),
            ));
        }
        let suite = parse_cipher_arg(update.cipher_suite, lang)?;

        let mut file = self.file.clone();
        if self.pin_host.is_none() {
            file.host = Some(host.to_string());
        }
        if self.pin_username.is_none() {
            file.username = Some(username.to_string());
        }
        if self.pin_cipher_suite.is_none() {
            file.cipher_suite = Some(suite.id());
        }

        let mut session_password = self.session_password.clone();
        if self.pin_password.is_none() {
            let entered = update
                .password
                .as_deref()
                .filter(|value| !value.is_empty())
                .map(ToString::to_string);
            if let Some(password) = entered {
                if update.save_password {
                    file.password = Some(password);
                    session_password = None;
                } else {
                    file.password = None;
                    session_password = Some(password);
                }
            } else if update.save_password {
                let current = self.effective_password().ok_or_else(|| {
                    DecfanError::InvalidInput(
                        pick(
                            lang,
                            "未提供密码：请输入密码，或取消勾选“保存密码”",
                            "no password provided: enter a password or uncheck \"Save password\"",
                        )
                        .to_string(),
                    )
                })?;
                file.password = Some(current);
                session_password = None;
            } else if let Some(current) = self.effective_password() {
                // Blank field: keep using the current password for this run,
                // but honour the unchecked box by removing it from disk.
                file.password = None;
                session_password = Some(current);
            } else {
                file.password = None;
                session_password = None;
            }
        }

        if let Some(path) = &self.path {
            save_file_to(path, &file)?;
        }
        self.file = file;
        self.session_password = session_password;
        self.load_error = None;
        Ok(self.view())
    }

    /// Switch the UI language and persist it to the config file on a
    /// best-effort basis.
    pub fn set_lang(&mut self, lang: Lang) -> SettingsView {
        self.lang = lang;
        if let Some(path) = self.path.as_ref().filter(|_| !self.pin_lang) {
            let mut file = self.file.clone();
            file.lang = Some(lang.code().to_string());
            match save_file_to(path, &file) {
                Ok(()) => self.file = file,
                Err(err) => record_error(&mut self.load_error, err.to_string()),
            }
        }
        self.view()
    }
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
            lang: None,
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

    fn temp_config_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("decfan-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn settings_update_layers_password_and_persists_fields() {
        let dir = temp_config_dir("settings-update");
        let path = dir.join("config.toml");
        let mut settings = Settings::load_from(&path, &Overrides::default(), 623).unwrap();
        assert!(!settings.view().configured);
        assert!(settings.client().is_err());

        // Session-only password: kept in memory, never written to disk.
        let view = settings
            .update(&SettingsUpdate {
                host: " 10.0.0.9 ".to_string(),
                username: "root".to_string(),
                cipher_suite: 17,
                password: Some("secret-session".to_string()),
                save_password: false,
            })
            .unwrap();
        assert!(view.configured);
        assert_eq!(view.host.as_deref(), Some("10.0.0.9"));
        assert!(view.has_password);
        assert!(!view.password_saved);
        assert!(!view.password_from_env);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("password"));
        assert!(!text.contains("secret-session"));
        assert_eq!(
            settings.effective_password().as_deref(),
            Some("secret-session")
        );
        let reloaded = Settings::load_from(&path, &Overrides::default(), 623).unwrap();
        assert!(!reloaded.view().has_password);
        assert_eq!(reloaded.view().cipher_suite, 17);
        assert_eq!(reloaded.effective_host().as_deref(), Some("10.0.0.9"));

        // Confirming "save" without retyping stores the session password.
        let view = settings
            .update(&SettingsUpdate {
                host: "10.0.0.9".to_string(),
                username: "root".to_string(),
                cipher_suite: 17,
                password: None,
                save_password: true,
            })
            .unwrap();
        assert!(view.password_saved);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("secret-session"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Typing a new password without saving drops the saved one.
        let view = settings
            .update(&SettingsUpdate {
                host: "10.0.0.9".to_string(),
                username: "root".to_string(),
                cipher_suite: 3,
                password: Some("secret-memory".to_string()),
                save_password: false,
            })
            .unwrap();
        assert!(view.has_password);
        assert!(!view.password_saved);
        assert_eq!(view.cipher_suite, 3);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("secret-session"));
        assert!(!text.contains("secret-memory"));

        // A blank field keeps using the current session password.
        let view = settings
            .update(&SettingsUpdate {
                host: "10.0.0.9".to_string(),
                username: "root".to_string(),
                cipher_suite: 3,
                password: None,
                save_password: false,
            })
            .unwrap();
        assert!(view.has_password);
        assert!(!view.password_saved);
        assert_eq!(
            settings.effective_password().as_deref(),
            Some("secret-memory")
        );

        // Unchecking "save" with a previously saved password removes the disk
        // copy but keeps using the password for this session.
        settings.session_password = None;
        settings.file.password = Some("saved-again".to_string());
        save_file_to(&path, &settings.file).unwrap();
        let view = settings
            .update(&SettingsUpdate {
                host: "10.0.0.9".to_string(),
                username: "root".to_string(),
                cipher_suite: 3,
                password: None,
                save_password: false,
            })
            .unwrap();
        assert!(view.has_password);
        assert!(!view.password_saved);
        assert_eq!(
            settings.effective_password().as_deref(),
            Some("saved-again")
        );
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("saved-again"));

        // Saving with no password available is rejected and changes nothing.
        let mut fresh = Settings::load_from(&path, &Overrides::default(), 623).unwrap();
        assert!(!fresh.view().has_password);
        let err = fresh
            .update(&SettingsUpdate {
                host: "10.0.0.9".to_string(),
                username: "root".to_string(),
                cipher_suite: 3,
                password: None,
                save_password: true,
            })
            .unwrap_err();
        assert!(matches!(err, DecfanError::InvalidInput(_)));

        // Invalid fields are rejected before touching the config file.
        let err = settings
            .update(&SettingsUpdate {
                host: "bad host".to_string(),
                username: "root".to_string(),
                cipher_suite: 3,
                password: Some("pw".to_string()),
                save_password: true,
            })
            .unwrap_err();
        assert!(matches!(err, DecfanError::InvalidInput(_)));
        let err = settings
            .update(&SettingsUpdate {
                host: "10.0.0.9".to_string(),
                username: "this-user-name-is-too-long".to_string(),
                cipher_suite: 3,
                password: Some("pw".to_string()),
                save_password: true,
            })
            .unwrap_err();
        assert!(matches!(err, DecfanError::InvalidInput(_)));
        let err = settings
            .update(&SettingsUpdate {
                host: "10.0.0.9".to_string(),
                username: "root".to_string(),
                cipher_suite: 99,
                password: Some("pw".to_string()),
                save_password: true,
            })
            .unwrap_err();
        assert!(matches!(err, DecfanError::InvalidInput(_)));
        assert_eq!(
            settings.effective_password().as_deref(),
            Some("saved-again"),
            "rejected updates must not touch the active password"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_pinned_values_are_not_overwritten() {
        let dir = temp_config_dir("settings-pinned");
        let path = dir.join("config.toml");
        save_file_to(
            &path,
            &FileConfig {
                host: Some("saved-host".to_string()),
                username: Some("saved-user".to_string()),
                password: Some("saved-pw".to_string()),
                cipher_suite: Some(3),
                lang: Some("en".to_string()),
            },
        )
        .unwrap();
        let overrides = Overrides {
            host: Some("pinned-host".to_string()),
            user: Some("pinned-user".to_string()),
            cipher_suite: Some(17),
            lang: Some("en".to_string()),
        };
        let mut settings = Settings::load_from(&path, &overrides, 623).unwrap();
        settings.pin_password = Some("env-pw".to_string());

        let view = settings.view();
        assert!(view.host_pinned);
        assert!(view.username_pinned);
        assert!(view.cipher_suite_pinned);
        assert!(view.password_from_env);
        assert!(view.password_saved);
        assert_eq!(view.host.as_deref(), Some("pinned-host"));
        assert_eq!(view.username.as_deref(), Some("pinned-user"));
        assert_eq!(view.cipher_suite, 17);
        assert_eq!(settings.effective_password().as_deref(), Some("env-pw"));

        let view = settings
            .update(&SettingsUpdate {
                host: "new-host".to_string(),
                username: "new-user".to_string(),
                cipher_suite: 3,
                password: Some("form-pw".to_string()),
                save_password: false,
            })
            .unwrap();
        assert_eq!(view.host.as_deref(), Some("pinned-host"));
        assert_eq!(view.username.as_deref(), Some("pinned-user"));
        assert_eq!(view.cipher_suite, 17);
        assert!(view.password_from_env);
        assert!(view.password_saved);
        assert_eq!(settings.effective_password().as_deref(), Some("env-pw"));

        let saved = load_file_from(&path).unwrap();
        assert_eq!(saved.host.as_deref(), Some("saved-host"));
        assert_eq!(saved.username.as_deref(), Some("saved-user"));
        assert_eq!(saved.cipher_suite, Some(3));
        assert_eq!(saved.password.as_deref(), Some("saved-pw"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_language_persists_unless_pinned() {
        let dir = temp_config_dir("settings-lang");
        let path = dir.join("config.toml");
        let mut settings = Settings::load_from(&path, &Overrides::default(), 623).unwrap();
        settings.set_lang(Lang::Zh);
        assert_eq!(settings.lang(), Lang::Zh);
        assert_eq!(load_file_from(&path).unwrap().lang.as_deref(), Some("zh"));
        assert_eq!(settings.view().lang, "zh");

        let pinned_overrides = Overrides {
            lang: Some("en".to_string()),
            ..Overrides::default()
        };
        let mut pinned = Settings::load_from(&path, &pinned_overrides, 623).unwrap();
        pinned.set_lang(Lang::Zh);
        assert_eq!(pinned.lang(), Lang::Zh);
        assert_eq!(
            load_file_from(&path).unwrap().lang.as_deref(),
            Some("zh"),
            "pinned language must not be written back"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
