//! Embedded web UI server (`decfan web` and the desktop window).
//!
//! The UI is served from assets compiled into the binary, so no Node.js
//! toolchain is needed. Only same-origin browser requests are accepted: the
//! `Host` header must be `localhost`, a loopback address or an IP literal, and
//! every state-changing request must carry a matching `Origin` header.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::{Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Router, serve as axum_serve};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::bmc;
use crate::config::{ResolvedConfig, Settings, SettingsUpdate, SettingsView};
use crate::error::{DecfanError, Result};
use crate::i18n::{Lang, pick};
use crate::preset::{PRESETS, find_preset};
use crate::sdr::{self, SensorDescriptor, SensorReading};

const INDEX_HTML: &str = include_str!("assets/index.html");
const STYLE_CSS: &str = include_str!("assets/style.css");
const APP_JS: &str = include_str!("assets/app.js");

/// How long parsed SDR descriptors are cached inside the web process.
const SDR_CACHE_TTL: Duration = Duration::from_secs(300);

#[derive(Clone)]
struct AppState {
    settings: Arc<Mutex<Settings>>,
    ipmi_lock: Arc<Mutex<()>>,
    sdr_cache: Arc<Mutex<Option<CachedSdr>>>,
    gui: bool,
}

struct CachedSdr {
    fetched_at: Instant,
    descriptors: Vec<SensorDescriptor>,
}

fn snapshot(state: &AppState) -> Settings {
    state
        .settings
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn clear_sdr_cache(state: &AppState) {
    *state
        .sdr_cache
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
}

/// Start the web server on an already bound listener and block until Ctrl+C.
///
/// `gui` marks requests as coming from the desktop window so the UI can open
/// the iDRAC console in the system browser instead of a new webview.
///
/// # Errors
/// Returns an error if the HTTP server fails.
pub async fn serve(settings: Settings, listener: tokio::net::TcpListener, gui: bool) -> Result<()> {
    let local_addr = listener
        .local_addr()
        .unwrap_or_else(|_| SocketAddr::new(IpAddr::from([127, 0, 0, 1]), 0));
    let lang = settings.lang();
    let app = router_with_settings(settings, gui);

    println!(
        "{}",
        match lang {
            Lang::Zh => format!("decfan Web 界面已启动：http://{local_addr}/ （按 Ctrl+C 停止）"),
            Lang::En =>
                format!("decfan web UI listening on http://{local_addr}/ (press Ctrl+C to stop)"),
        }
    );
    if local_addr.ip().is_unspecified() {
        println!(
            "{}",
            pick(
                lang,
                "请通过本机的 IP 地址访问（出于安全考虑，非 IP 的主机名会被拒绝）。",
                "Open it via this machine's IP address (for security, non-IP host names are rejected).",
            )
        );
    }

    axum_serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

/// Build the web application router for the given resolved BMC configuration.
///
/// Exposed so tests (and embedders) can serve or exercise the same routes as
/// [`serve`] without binding a TCP port. Settings changes are kept in memory
/// only; use [`router_with_settings`] for file persistence.
#[must_use = "the router does nothing unless it is served or exercised"]
pub fn router(config: ResolvedConfig) -> Router {
    router_with_settings(Settings::from_resolved(config), false)
}

/// Build the web application router around mutable [`Settings`].
#[must_use = "the router does nothing unless it is served or exercised"]
pub fn router_with_settings(settings: Settings, gui: bool) -> Router {
    let state = AppState {
        settings: Arc::new(Mutex::new(settings)),
        ipmi_lock: Arc::new(Mutex::new(())),
        sdr_cache: Arc::new(Mutex::new(None)),
        gui,
    };
    Router::new()
        .route("/", get(index))
        .route("/style.css", get(style_css))
        .route("/app.js", get(app_js))
        .route("/api/info", get(api_info))
        .route("/api/settings", get(api_settings).post(api_settings_update))
        .route("/api/lang", post(api_lang))
        .route("/api/open-idrac", post(api_open_idrac))
        .route("/api/sensors", get(api_sensors))
        .route("/api/fans/all", post(api_fans_all))
        .route("/api/fans/one", post(api_fans_one))
        .route("/api/fans/preset", post(api_fans_preset))
        .route("/api/fans/auto", post(api_fans_auto))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security_middleware,
        ))
        .with_state(state)
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

async fn security_middleware(
    State(_state): State<AppState>,
    request: axum::extract::Request,
    next: Next,
) -> Response {
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let Some(host) = host else {
        return (StatusCode::BAD_REQUEST, "missing Host header").into_response();
    };
    if !is_allowed_host(host) {
        return (StatusCode::FORBIDDEN, "host not allowed").into_response();
    }

    let method = request.method().clone();
    if matches!(
        method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        let origin = request
            .headers()
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("");
        let expected = format!("http://{host}");
        if !origin.eq_ignore_ascii_case(&expected) {
            return (StatusCode::FORBIDDEN, "origin not allowed").into_response();
        }
    }

    next.run(request).await
}

fn is_allowed_host(host_header: &str) -> bool {
    if host_header.chars().any(char::is_whitespace) {
        return false;
    }
    let Some(hostname) = host_name(host_header) else {
        return false;
    };
    let lower = hostname.to_ascii_lowercase();
    if lower == "localhost" || lower == "127.0.0.1" || lower == "::1" {
        return true;
    }
    lower.parse::<IpAddr>().is_ok()
}

fn host_name(host_header: &str) -> Option<&str> {
    if let Some(rest) = host_header.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = &rest[..end];
        let after = &rest[end + 1..];
        if after.is_empty()
            || (after.starts_with(':') && after[1..].chars().all(|ch| ch.is_ascii_digit()))
        {
            Some(host)
        } else {
            None
        }
    } else if let Some((host, port)) = host_header.rsplit_once(':') {
        if host.contains(':') {
            // Unbracketed IPv6 or malformed host.
            return None;
        }
        if port.is_empty() || !port.chars().all(|ch| ch.is_ascii_digit()) {
            return None;
        }
        Some(host)
    } else {
        Some(host_header)
    }
}

async fn index() -> Html<&'static str> {
    Html(INDEX_HTML)
}

async fn style_css() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        STYLE_CSS,
    )
}

async fn app_js() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        APP_JS,
    )
}

#[derive(Serialize)]
struct InfoResponse {
    version: &'static str,
    lang: &'static str,
    host: Option<String>,
    idrac_url: Option<String>,
    configured: bool,
    gui: bool,
    presets: Vec<PresetInfo>,
}

#[derive(Serialize)]
struct PresetInfo {
    key: &'static str,
    label: &'static str,
    speeds: [u8; 6],
}

async fn api_info(State(state): State<AppState>) -> Json<InfoResponse> {
    let settings = snapshot(&state);
    let view = settings.view();
    Json(InfoResponse {
        version: env!("CARGO_PKG_VERSION"),
        lang: view.lang,
        host: view.host,
        idrac_url: settings.idrac_url(),
        configured: view.configured,
        gui: state.gui,
        presets: PRESETS
            .iter()
            .map(|preset| PresetInfo {
                key: preset.key,
                label: preset.label,
                speeds: preset.speeds,
            })
            .collect(),
    })
}

async fn api_settings(State(state): State<AppState>) -> Json<SettingsView> {
    let settings = snapshot(&state);
    Json(settings.view())
}

#[derive(Deserialize)]
struct SettingsRequest {
    host: String,
    username: String,
    cipher_suite: u8,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    save_password: bool,
}

async fn api_settings_update(
    State(state): State<AppState>,
    payload: std::result::Result<Json<SettingsRequest>, JsonRejection>,
) -> std::result::Result<Json<SettingsView>, ApiError> {
    let Json(request) = payload.map_err(|err| ApiError::bad_request(err.body_text()))?;
    let update = SettingsUpdate {
        host: request.host,
        username: request.username,
        cipher_suite: request.cipher_suite,
        password: request.password,
        save_password: request.save_password,
    };
    let view = {
        let mut settings = state
            .settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        settings
            .update(&update)
            .map_err(|err| ApiError::from_decfan(&err))?
    };
    // A different BMC or credential may expose a different SDR repository.
    clear_sdr_cache(&state);
    Ok(Json(view))
}

#[derive(Deserialize)]
struct LangRequest {
    lang: String,
}

#[derive(Serialize)]
struct LangResponse {
    ok: bool,
    lang: &'static str,
}

async fn api_lang(
    State(state): State<AppState>,
    payload: std::result::Result<Json<LangRequest>, JsonRejection>,
) -> std::result::Result<Json<LangResponse>, ApiError> {
    let Json(request) = payload.map_err(|err| ApiError::bad_request(err.body_text()))?;
    let lang = Lang::parse(&request.lang)
        .ok_or_else(|| ApiError::bad_request("invalid language; expected zh or en"))?;
    let view = {
        let mut settings = state
            .settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        settings.set_lang(lang)
    };
    Ok(Json(LangResponse {
        ok: true,
        lang: view.lang,
    }))
}

#[derive(Serialize)]
struct OpenIdracResponse {
    ok: bool,
    url: String,
}

async fn api_open_idrac(
    State(state): State<AppState>,
) -> std::result::Result<Json<OpenIdracResponse>, ApiError> {
    let settings = snapshot(&state);
    let url = settings.idrac_url().ok_or_else(|| {
        ApiError::bad_request("BMC host is not configured: fill it in Settings first")
    })?;
    let lang = settings.lang();
    let target = url.clone();
    tokio::task::spawn_blocking(move || crate::open::open_url(&target, lang))
        .await
        .map_err(|err| ApiError::internal(format!("open task failed: {err}")))??;
    Ok(Json(OpenIdracResponse { ok: true, url }))
}

#[derive(Serialize)]
struct SensorsResponse {
    sensors: Vec<SensorReading>,
}

async fn api_sensors(
    State(state): State<AppState>,
) -> std::result::Result<Json<SensorsResponse>, ApiError> {
    let settings = snapshot(&state);
    let readings = tokio::task::spawn_blocking(move || -> Result<Vec<SensorReading>> {
        let _guard = state
            .ipmi_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let client = settings.client()?;
        let mut session = client.session()?;

        let cached = {
            let cache = state
                .sdr_cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            cache
                .as_ref()
                .filter(|cached| cached.fetched_at.elapsed() < SDR_CACHE_TTL)
                .map(|cached| cached.descriptors.clone())
        };
        let descriptors = if let Some(descriptors) = cached {
            descriptors
        } else {
            let descriptors = sdr::read_sensor_descriptors(&mut session)?;
            let mut cache = state
                .sdr_cache
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *cache = Some(CachedSdr {
                fetched_at: Instant::now(),
                descriptors: descriptors.clone(),
            });
            descriptors
        };
        Ok(sdr::read_sensor_values(&mut session, &descriptors))
    })
    .await
    .map_err(|err| ApiError::internal(format!("sensor task failed: {err}")))??;
    Ok(Json(SensorsResponse { sensors: readings }))
}

#[derive(Deserialize)]
struct AllFansRequest {
    percent: i64,
}

#[derive(Serialize)]
struct AllFansResponse {
    ok: bool,
    percent: u8,
}

async fn api_fans_all(
    State(state): State<AppState>,
    payload: std::result::Result<Json<AllFansRequest>, JsonRejection>,
) -> std::result::Result<Json<AllFansResponse>, ApiError> {
    let Json(request) = payload.map_err(|err| ApiError::bad_request(err.body_text()))?;
    let settings = snapshot(&state);
    let percent = tokio::task::spawn_blocking(move || -> Result<u8> {
        let _guard = state
            .ipmi_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        bmc::set_all_fans(&settings.client()?, request.percent)
    })
    .await
    .map_err(|err| ApiError::internal(format!("fan task failed: {err}")))??;
    Ok(Json(AllFansResponse { ok: true, percent }))
}

#[derive(Deserialize)]
struct OneFanRequest {
    fan: i64,
    percent: i64,
}

#[derive(Serialize)]
struct OneFanResponse {
    ok: bool,
    fan: u8,
    percent: u8,
}

async fn api_fans_one(
    State(state): State<AppState>,
    payload: std::result::Result<Json<OneFanRequest>, JsonRejection>,
) -> std::result::Result<Json<OneFanResponse>, ApiError> {
    let Json(request) = payload.map_err(|err| ApiError::bad_request(err.body_text()))?;
    let settings = snapshot(&state);
    let (fan, percent) = tokio::task::spawn_blocking(move || -> Result<(u8, u8)> {
        let _guard = state
            .ipmi_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        bmc::set_single_fan(&settings.client()?, request.fan, request.percent)
    })
    .await
    .map_err(|err| ApiError::internal(format!("fan task failed: {err}")))??;
    Ok(Json(OneFanResponse {
        ok: true,
        fan,
        percent,
    }))
}

#[derive(Deserialize)]
struct PresetRequest {
    preset: String,
}

#[derive(Serialize)]
struct PresetResponse {
    ok: bool,
    preset: &'static str,
    speeds: [u8; 6],
}

async fn api_fans_preset(
    State(state): State<AppState>,
    payload: std::result::Result<Json<PresetRequest>, JsonRejection>,
) -> std::result::Result<Json<PresetResponse>, ApiError> {
    let Json(request) = payload.map_err(|err| ApiError::bad_request(err.body_text()))?;
    let preset = find_preset(&request.preset).ok_or_else(|| {
        ApiError::bad_request(format!(
            "unknown preset {:?}; available: silent, one-left, one-right, two-eco, two-125w",
            request.preset
        ))
    })?;
    let settings = snapshot(&state);
    tokio::task::spawn_blocking(move || -> Result<()> {
        let _guard = state
            .ipmi_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        bmc::apply_preset(&settings.client()?, &preset)
    })
    .await
    .map_err(|err| ApiError::internal(format!("fan task failed: {err}")))??;
    Ok(Json(PresetResponse {
        ok: true,
        preset: preset.key,
        speeds: preset.speeds,
    }))
}

#[derive(Serialize)]
struct SimpleResponse {
    ok: bool,
}

async fn api_fans_auto(
    State(state): State<AppState>,
) -> std::result::Result<Json<SimpleResponse>, ApiError> {
    let settings = snapshot(&state);
    tokio::task::spawn_blocking(move || -> Result<()> {
        let _guard = state
            .ipmi_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        bmc::reset_fans_to_auto(&settings.client()?)
    })
    .await
    .map_err(|err| ApiError::internal(format!("fan task failed: {err}")))??;
    Ok(Json(SimpleResponse { ok: true }))
}

struct ApiError {
    status: StatusCode,
    kind: &'static str,
    message: String,
}

impl ApiError {
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            kind: "invalid_input",
            message: message.into(),
        }
    }

    fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            kind: "internal",
            message: message.into(),
        }
    }

    fn from_decfan(err: &DecfanError) -> Self {
        let status = match err {
            DecfanError::Config(_) | DecfanError::InvalidInput(_) | DecfanError::Json(_) => {
                StatusCode::BAD_REQUEST
            }
            DecfanError::Auth(_) => StatusCode::UNAUTHORIZED,
            DecfanError::Timeout => StatusCode::GATEWAY_TIMEOUT,
            DecfanError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
            DecfanError::Ipmi(_) | DecfanError::Protocol(_) | DecfanError::Completion { .. } => {
                StatusCode::BAD_GATEWAY
            }
        };
        Self {
            status,
            kind: err.kind(),
            message: err.to_string(),
        }
    }
}

impl From<DecfanError> for ApiError {
    fn from(err: DecfanError) -> Self {
        Self::from_decfan(&err)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = Json(json!({
            "ok": false,
            "kind": self.kind,
            "error": self.message,
        }));
        (self.status, body).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_validation_accepts_loopback_and_ip_literals() {
        assert!(is_allowed_host("localhost:8080"));
        assert!(is_allowed_host("127.0.0.1:8080"));
        assert!(is_allowed_host("[::1]:8080"));
        assert!(is_allowed_host("192.168.1.50:8080"));
        assert!(is_allowed_host("[fe80::1]:8080"));
    }

    #[test]
    fn host_validation_rejects_dns_names_and_garbage() {
        assert!(!is_allowed_host("evil.example:8080"));
        assert!(!is_allowed_host("localhost.evil.example"));
        assert!(!is_allowed_host("127.0.0.1:80:80"));
        assert!(!is_allowed_host("127.0.0.1 evil"));
        assert!(!is_allowed_host("[::1]x"));
        assert!(!is_allowed_host(""));
    }
}
