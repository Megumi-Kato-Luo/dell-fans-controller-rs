//! Command-line interface definition and command implementations.

use std::fmt::Write as _;
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use crate::bmc;
use crate::config::{self, Overrides};
use crate::error::{DecfanError, Result};
use crate::i18n::{Lang, pick};
use crate::open::open_url;
use crate::preset::{PRESETS, find_preset};
use crate::sdr::SensorReading;
use crate::web;

/// Cross-platform Dell server fan controller (native IPMI over LAN).
#[derive(Debug, Parser)]
#[command(
    name = "decfan",
    version,
    about = "Control Dell server fans over the LAN using native IPMI (RMCP+)",
    after_help = "Run without a command to open the desktop window.",
    disable_help_subcommand = true
)]
pub struct Cli {
    #[command(flatten)]
    pub global: GlobalArgs,

    #[command(subcommand)]
    pub command: Option<Command>,
}

/// Global options accepted before or after the subcommand.
#[derive(Debug, Clone, Default, Args)]
pub struct GlobalArgs {
    /// BMC / iDRAC host name or IP address (overrides `DECFAN_HOST` and config)
    #[arg(long, global = true, value_name = "HOST")]
    pub host: Option<String>,

    /// IPMI user name (overrides `DECFAN_USER` and config)
    #[arg(long, global = true, value_name = "USER")]
    pub user: Option<String>,

    /// RMCP+ cipher suite: 3 (HMAC-SHA1) or 17 (HMAC-SHA256)
    #[arg(long, global = true, value_name = "3|17")]
    pub cipher_suite: Option<u8>,

    /// UI language: zh, en or auto
    #[arg(long, global = true, value_name = "LANG")]
    pub lang: Option<String>,
}

impl GlobalArgs {
    fn overrides(&self) -> Overrides {
        Overrides {
            host: self.host.clone(),
            user: self.user.clone(),
            cipher_suite: self.cipher_suite,
            lang: self.lang.clone(),
        }
    }
}

/// Available commands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Open the desktop window (default when no command is given)
    Gui,

    /// Show temperature, fan, voltage and current sensors
    Sensors,

    /// Set all fans (or one fan with --fan) to a fixed speed
    Set(SetArgs),

    /// Restore automatic fan control
    Reset,

    /// List presets, or apply one by name
    Preset(PresetArgs),

    /// Open the iDRAC web console in the default browser
    Open,

    /// Inspect or change the saved configuration
    Config(ConfigArgs),

    /// Run the embedded web UI
    Web(WebArgs),

    /// Show version, license and credits
    About,
}

/// Arguments for `decfan set`.
#[derive(Debug, Args)]
pub struct SetArgs {
    /// Fan index 0..=5 (0 = `Fan_1` ... 5 = `Fan_6`). Omit to set all fans.
    #[arg(long, value_name = "0-5")]
    pub fan: Option<i64>,

    /// Fan speed percentage, 10-100
    #[arg(value_name = "PERCENT", allow_hyphen_values = true)]
    pub percent: i64,
}

/// Arguments for `decfan preset`.
#[derive(Debug, Args)]
pub struct PresetArgs {
    /// Preset name (silent, one-left, one-right, two-eco, two-125w) or "list"
    #[arg(value_name = "NAME")]
    pub name: Option<String>,
}

/// Arguments for `decfan config`.
#[derive(Debug, Args)]
pub struct ConfigArgs {
    #[command(subcommand)]
    pub command: ConfigCommand,
}

/// Subcommands of `decfan config`.
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Show the configuration file location and current settings (no secrets)
    Show,

    /// Change saved settings; passwords are never accepted on the command line
    Set(ConfigSetArgs),

    /// Import host and user name from the original config.ini (password is not imported)
    ImportIni {
        /// Path to the original application's config.ini
        #[arg(value_name = "PATH")]
        path: PathBuf,
    },
}

/// Options for `decfan config set`.
#[derive(Debug, Args)]
pub struct ConfigSetArgs {
    /// Save the BMC host name or IP address
    #[arg(long, value_name = "HOST")]
    pub host: Option<String>,

    /// Save the IPMI user name
    #[arg(long, value_name = "USER")]
    pub user: Option<String>,

    /// Save the preferred cipher suite (3 or 17)
    #[arg(long, value_name = "3|17")]
    pub cipher_suite: Option<u8>,

    /// Prompt (without echo) and save the IPMI password
    #[arg(long)]
    pub save_password: bool,

    /// Remove any saved IPMI password
    #[arg(long, conflicts_with = "save_password")]
    pub clear_password: bool,
}

/// Arguments for `decfan web`.
#[derive(Debug, Args)]
pub struct WebArgs {
    /// Address to listen on. Use a non-loopback address (for example
    /// 0.0.0.0:8080) to expose the UI on the network.
    #[arg(long, value_name = "ADDR", default_value = "127.0.0.1:8080")]
    pub listen: String,
}

/// Parse arguments and execute the selected command.
///
/// # Errors
/// Returns any configuration, validation, IPMI or HTTP server error.
pub fn run() -> Result<()> {
    let cli = Cli::parse();
    let overrides = cli.global.overrides();
    match cli.command {
        None | Some(Command::Gui) => cmd_gui(&overrides),
        Some(Command::Sensors) => cmd_sensors(&overrides),
        Some(Command::Set(args)) => cmd_set(&overrides, &args),
        Some(Command::Reset) => cmd_reset(&overrides),
        Some(Command::Preset(args)) => cmd_preset(&overrides, &args),
        Some(Command::Open) => cmd_open(&overrides),
        Some(Command::Config(args)) => cmd_config(&overrides, &args),
        Some(Command::Web(args)) => cmd_web(&overrides, &args),
        Some(Command::About) => {
            let lang = config::detect_lang(&overrides);
            print_about(lang);
            Ok(())
        }
    }
}

fn cmd_gui(overrides: &Overrides) -> Result<()> {
    #[cfg(feature = "gui")]
    {
        crate::gui::run(overrides)
    }
    #[cfg(not(feature = "gui"))]
    {
        let _ = overrides;
        Err(DecfanError::Config(
            "this build was compiled without desktop GUI support; rebuild with the default \"gui\" feature".to_string(),
        ))
    }
}

fn cmd_sensors(overrides: &Overrides) -> Result<()> {
    let cfg = config::resolve(overrides, true)?;
    let sensors = bmc::fetch_sensors(&cfg.client())?;
    print_sensors(&sensors, cfg.lang);
    Ok(())
}

fn cmd_set(overrides: &Overrides, args: &SetArgs) -> Result<()> {
    let cfg = config::resolve(overrides, true)?;
    let client = cfg.client();
    if let Some(fan) = args.fan {
        let (fan, percent) = bmc::set_single_fan(&client, fan, args.percent)?;
        let fan_number = u16::from(fan) + 1;
        println!(
            "{}",
            match cfg.lang {
                Lang::Zh => format!("Fan_{fan_number}（索引 {fan}）已设置为 {percent}%。"),
                Lang::En => format!("Fan_{fan_number} (index {fan}) set to {percent}%."),
            }
        );
    } else {
        let percent = bmc::set_all_fans(&client, args.percent)?;
        println!(
            "{}",
            match cfg.lang {
                Lang::Zh => format!("所有风扇已设置为 {percent}%。"),
                Lang::En => format!("All fans set to {percent}%."),
            }
        );
    }
    Ok(())
}

fn cmd_reset(overrides: &Overrides) -> Result<()> {
    let cfg = config::resolve(overrides, true)?;
    bmc::reset_fans_to_auto(&cfg.client())?;
    println!(
        "{}",
        pick(
            cfg.lang,
            "已恢复为自动风扇控制模式。",
            "Fan control restored to automatic mode."
        )
    );
    Ok(())
}

fn cmd_preset(overrides: &Overrides, args: &PresetArgs) -> Result<()> {
    let lang = config::detect_lang(overrides);
    let Some(name) = args.name.as_deref() else {
        print_preset_list(lang);
        return Ok(());
    };
    if name.eq_ignore_ascii_case("list") {
        print_preset_list(lang);
        return Ok(());
    }
    let Some(preset) = find_preset(name) else {
        print_preset_list(lang);
        return Err(DecfanError::InvalidInput(match lang {
            Lang::Zh => format!("未知的预设 {name:?}；可用预设见上方列表"),
            Lang::En => format!("unknown preset {name:?}; available presets are listed above"),
        }));
    };
    let cfg = config::resolve(overrides, true)?;
    bmc::apply_preset(&cfg.client(), &preset)?;
    let speeds = preset
        .speeds
        .iter()
        .map(u8::to_string)
        .collect::<Vec<_>>()
        .join(" / ");
    println!(
        "{}",
        match cfg.lang {
            Lang::Zh => format!(
                "已应用预设 {}（{}）：各风扇转速为 {speeds}%。",
                preset.label,
                preset_label_zh(preset.key)
            ),
            Lang::En => format!("Applied preset {}: fan speeds {speeds}%.", preset.label),
        }
    );
    Ok(())
}

fn cmd_open(overrides: &Overrides) -> Result<()> {
    let summary = config::summary(overrides)?;
    let host = summary.host.ok_or_else(|| {
        DecfanError::Config(
            pick(
                summary.lang,
                "未配置 BMC 主机地址：请设置 DECFAN_HOST、传入 --host，或运行 `decfan config set --host <IP>`",
                "BMC host is not configured: set DECFAN_HOST, pass --host, or run `decfan config set --host <IP>`",
            )
            .to_string(),
        )
    })?;
    open_url(&crate::open::idrac_url(&host), summary.lang)
}

fn cmd_web(overrides: &Overrides, args: &WebArgs) -> Result<()> {
    let settings = config::Settings::load(overrides, 623)?;
    let addr = resolve_listen_addr(&args.listen)?;
    if !addr.ip().is_loopback() {
        eprintln!(
            "{}",
            match settings.lang() {
                Lang::Zh => format!(
                    "警告：Web 服务正在非回环地址 {addr} 上监听。任何能访问该端口的设备都可以控制服务器风扇转速并修改设置（包括输入 BMC 密码）。仅在可信网络中使用，并考虑配置防火墙。"
                ),
                Lang::En => format!(
                    "Warning: the web UI is listening on non-loopback address {addr}. Anyone who can reach this port can change server fan speeds and edit settings (including entering the BMC password). Use only on a trusted network and consider a firewall."
                ),
            }
        );
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|err| DecfanError::Config(format!("cannot start async runtime: {err}")))?;
    runtime.block_on(async move {
        let std_listener = std::net::TcpListener::bind(addr)?;
        std_listener.set_nonblocking(true)?;
        let listener = tokio::net::TcpListener::from_std(std_listener)?;
        web::serve(settings, listener, false).await
    })
}

fn resolve_listen_addr(value: &str) -> Result<SocketAddr> {
    value
        .to_socket_addrs()
        .ok()
        .and_then(|mut addrs| addrs.next())
        .ok_or_else(|| {
            DecfanError::InvalidInput(format!(
                "invalid listen address {value:?}; expected something like 127.0.0.1:8080"
            ))
        })
}

fn cmd_config(overrides: &Overrides, args: &ConfigArgs) -> Result<()> {
    match &args.command {
        ConfigCommand::Show => {
            let summary = config::summary(overrides)?;
            print_config_summary(&summary);
            Ok(())
        }
        ConfigCommand::Set(args) => cmd_config_set(overrides, args),
        ConfigCommand::ImportIni { path } => cmd_config_import(overrides, path),
    }
}

fn cmd_config_set(overrides: &Overrides, args: &ConfigSetArgs) -> Result<()> {
    let lang = config::detect_lang(overrides);
    if args.host.is_none()
        && args.user.is_none()
        && args.cipher_suite.is_none()
        && !args.save_password
        && !args.clear_password
    {
        return Err(DecfanError::InvalidInput(
            pick(
                lang,
                "没有要修改的内容：请指定 --host、--user、--cipher-suite、--save-password 或 --clear-password",
                "nothing to change: specify --host, --user, --cipher-suite, --save-password or --clear-password",
            )
            .to_string(),
        ));
    }

    let mut file = config::load_file()?;
    if let Some(host) = &args.host {
        let host = host.trim();
        if host.is_empty() {
            return Err(DecfanError::InvalidInput(
                pick(lang, "主机地址不能为空", "host must not be empty").to_string(),
            ));
        }
        file.host = Some(host.to_string());
    }
    if let Some(user) = &args.user {
        let user = user.trim();
        if user.is_empty() {
            return Err(DecfanError::InvalidInput(
                pick(lang, "用户名不能为空", "user name must not be empty").to_string(),
            ));
        }
        if user.len() > 16 {
            return Err(DecfanError::InvalidInput(
                pick(
                    lang,
                    "IPMI 用户名不能超过 16 个字节",
                    "IPMI user name must be at most 16 bytes",
                )
                .to_string(),
            ));
        }
        file.username = Some(user.to_string());
    }
    if let Some(suite) = args.cipher_suite {
        let suite = config::parse_cipher_arg(suite, lang)?;
        file.cipher_suite = Some(suite.id());
    }
    if args.save_password {
        let password = config::password_for_saving(lang)?;
        file.password = Some(password);
    }
    if args.clear_password {
        file.password = None;
    }

    let path = config::save_file(&file)?;
    println!(
        "{}",
        match lang {
            Lang::Zh => format!("配置已保存到 {}", path.display()),
            Lang::En => format!("Configuration saved to {}", path.display()),
        }
    );
    if args.save_password {
        println!(
            "{}",
            pick(
                lang,
                "密码已保存（未加密，配置文件在 Linux 上权限为 0600）。",
                "The password was saved (as plain text; the file is mode 0600 on Linux).",
            )
        );
    }
    Ok(())
}

fn cmd_config_import(overrides: &Overrides, path: &std::path::Path) -> Result<()> {
    let lang = config::detect_lang(overrides);
    let (host, user) = config::parse_legacy_ini(path)?;
    if host.is_none() && user.is_none() {
        return Err(DecfanError::Config(
            pick(
                lang,
                "在 config.ini 的 [ipmi] 段中未找到 ip 或 user",
                "no ip or user found in the [ipmi] section of config.ini",
            )
            .to_string(),
        ));
    }
    let mut file = config::load_file()?;
    if let Some(host) = &host {
        file.host = Some(host.clone());
    }
    if let Some(user) = &user {
        if user.len() > 16 {
            return Err(DecfanError::InvalidInput(
                pick(
                    lang,
                    "config.ini 中的用户名超过 16 个字节",
                    "the user name in config.ini exceeds 16 bytes",
                )
                .to_string(),
            ));
        }
        file.username = Some(user.clone());
    }
    let saved_path = config::save_file(&file)?;
    println!(
        "{}",
        match lang {
            Lang::Zh => format!(
                "已从 {} 导入：ip={}，user={}（未导入密码），保存到 {}",
                path.display(),
                host.as_deref().unwrap_or("(未修改)"),
                user.as_deref().unwrap_or("(未修改)"),
                saved_path.display()
            ),
            Lang::En => format!(
                "Imported from {}: ip={}, user={} (password was not imported), saved to {}",
                path.display(),
                host.as_deref().unwrap_or("(unchanged)"),
                user.as_deref().unwrap_or("(unchanged)"),
                saved_path.display()
            ),
        }
    );
    println!(
        "{}",
        pick(
            lang,
            "请通过 DECFAN_PASSWORD 或在终端输入来提供密码。",
            "Provide the password through DECFAN_PASSWORD or an interactive prompt when connecting.",
        )
    );
    Ok(())
}

fn print_sensors(sensors: &[SensorReading], lang: Lang) {
    let headers: [&str; 8] = match lang {
        Lang::Zh => [
            "传感器",
            "读数",
            "单位",
            "状态",
            "Fault下限",
            "警告下限",
            "警告上限",
            "Fault上限",
        ],
        Lang::En => [
            "Sensor",
            "Reading",
            "Unit",
            "Status",
            "Fault Low",
            "Warn Low",
            "Warn High",
            "Fault High",
        ],
    };
    let widths = [24usize, 10, 13, 6, 10, 10, 10, 10];
    let print_row = |cells: [&str; 8]| {
        let mut line = String::new();
        for (index, cell) in cells.iter().enumerate() {
            if index > 0 {
                line.push(' ');
            }
            if index == 7 {
                line.push_str(cell);
            } else {
                let width = widths[index];
                let _ = write!(&mut line, "{cell:<width$}");
            }
        }
        println!("{line}");
    };

    print_row(headers);
    let separator: String = widths
        .iter()
        .map(|width| "-".repeat(*width))
        .collect::<Vec<_>>()
        .join(" ");
    println!("{separator}");
    for sensor in sensors {
        print_row([
            &sensor.name,
            &sensor.reading,
            &sensor.unit,
            &sensor.status,
            &sensor.lower_critical,
            &sensor.lower_non_critical,
            &sensor.upper_non_critical,
            &sensor.upper_critical,
        ]);
    }
    if sensors.is_empty() {
        println!(
            "{}",
            pick(
                lang,
                "未找到匹配的传感器。",
                "No matching sensors were found."
            )
        );
    }
}

fn preset_label_zh(key: &str) -> &'static str {
    match key {
        "silent" => "静音模式",
        "one-left" => "单节点模式（左）",
        "one-right" => "单节点模式（右）",
        "two-eco" => "双节点模式（节能）",
        "two-125w" => "双节点模式（125W）",
        _ => "",
    }
}

fn print_preset_list(lang: Lang) {
    println!(
        "{}",
        pick(lang, "可用的风扇预设：", "Available fan presets:")
    );
    for preset in &PRESETS {
        let label = match lang {
            Lang::Zh => preset_label_zh(preset.key),
            Lang::En => preset.label,
        };
        let speeds = preset
            .speeds
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(" / ");
        println!("  {:<10} {:<26} {speeds}", preset.key, label);
    }
    println!(
        "{}",
        pick(
            lang,
            "用法：decfan preset <名称>（名称可使用 key 或原版英文名称）",
            "Usage: decfan preset <name> (use the key or the original English label)",
        )
    );
}

fn print_config_summary(summary: &config::ConfigSummary) {
    let lang = summary.lang;
    let yes_no = |value: bool| match (lang, value) {
        (Lang::Zh, true) => "是",
        (Lang::Zh, false) => "否",
        (Lang::En, true) => "yes",
        (Lang::En, false) => "no",
    };
    let state = if summary.exists {
        pick(lang, "（存在）", "(exists)")
    } else {
        pick(lang, "（不存在）", "(missing)")
    };
    println!(
        "{}: {} {}",
        pick(lang, "配置文件", "Config file"),
        summary.path.display(),
        state
    );
    println!(
        "{}: {}",
        pick(lang, "BMC 主机", "BMC host"),
        summary
            .host
            .as_deref()
            .unwrap_or(pick(lang, "(未配置)", "(not configured)"))
    );
    println!(
        "{}: {}",
        pick(lang, "用户名", "User name"),
        summary
            .username
            .as_deref()
            .unwrap_or(pick(lang, "(未配置)", "(not configured)"))
    );
    println!(
        "{}: {}",
        pick(lang, "加密套件", "Cipher suite"),
        summary.cipher_suite
    );
    println!("{}: {}", pick(lang, "界面语言", "Language"), lang.code());
    println!(
        "{}: {}",
        pick(lang, "已保存密码", "Saved password"),
        yes_no(summary.password_saved)
    );
    println!(
        "{}: {}",
        pick(lang, "环境变量 DECFAN_PASSWORD", "DECFAN_PASSWORD set"),
        yes_no(summary.password_env)
    );
}

fn print_about(lang: Lang) {
    let version = env!("CARGO_PKG_VERSION");
    match lang {
        Lang::Zh => {
            println!("decfan {version} — 戴尔服务器风扇调速工具（原生 Rust IPMI over LAN 实现）");
            println!("许可证：Apache-2.0");
            println!(
                "致谢：功能与预设源自 zzccchen/DellEmcFansController 原版项目，特此保留原作者署名。"
            );
            println!("项目仓库：{}", env!("CARGO_PKG_REPOSITORY"));
        }
        Lang::En => {
            println!("decfan {version} — Dell server fan controller (native Rust IPMI over LAN)");
            println!("License: Apache-2.0");
            println!(
                "Credits: functionality and presets follow the original zzccchen/DellEmcFansController project."
            );
            println!("Repository: {}", env!("CARGO_PKG_REPOSITORY"));
        }
    }
}
