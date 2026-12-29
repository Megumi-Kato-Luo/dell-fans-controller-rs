//! Desktop window (`decfan` without arguments or `decfan gui`).
//!
//! The window hosts the same embedded web UI used by `decfan web`, served on
//! an ephemeral loopback port, so all UI and IPMI logic is shared. The local
//! server is only reachable from this machine and is protected by the same
//! `Host`/`Origin` checks as the browser UI.

use std::net::SocketAddr;
use std::sync::mpsc;
use std::thread;

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::window::{Icon, WindowBuilder};
use wry::WebViewBuilder;

use crate::config::{self, Overrides};
use crate::error::{DecfanError, Result};
use crate::web;

const WINDOW_TITLE: &str = "decfan";
const WINDOW_WIDTH: f64 = 1080.0;
const WINDOW_HEIGHT: f64 = 780.0;
const MIN_WIDTH: f64 = 860.0;
const MIN_HEIGHT: f64 = 600.0;
const ICON_SIZE: u32 = 64;
const ICON_RGBA: &[u8] = include_bytes!("assets/icon.rgba");

/// Open the desktop window running the embedded UI and block until it closes.
///
/// # Errors
/// Returns an error if settings cannot be loaded, the local UI server cannot
/// start, or the system webview/window cannot be created.
pub fn run(overrides: &Overrides) -> Result<()> {
    let settings = config::Settings::load(overrides, 623)?;
    let addr = start_local_server(settings)?;

    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(WINDOW_TITLE)
        .with_inner_size(LogicalSize::new(WINDOW_WIDTH, WINDOW_HEIGHT))
        .with_min_inner_size(LogicalSize::new(MIN_WIDTH, MIN_HEIGHT))
        .with_window_icon(window_icon())
        .build(&event_loop)
        .map_err(|err| DecfanError::Config(format!("cannot create window: {err}")))?;

    let url = format!("http://{addr}/");
    let allowed_prefix = format!("http://{addr}");
    let builder = WebViewBuilder::new()
        .with_url(&url)
        .with_devtools(cfg!(debug_assertions))
        .with_navigation_handler(move |target| target.starts_with(&allowed_prefix))
        // Links that would open a new window are handled through the backend
        // (`/api/open-idrac`) so they open in the system browser; deny any
        // other popup.
        .with_new_window_req_handler(|_url, _features| wry::NewWindowResponse::Deny);

    let _webview = build_webview(builder, &window)?;

    // Double-clicking the executable creates a dedicated console window; hide
    // it once the desktop window exists. Consoles shared with a shell are left
    // untouched so command-line usage keeps printing normally.
    #[cfg(windows)]
    hide_console_if_owned();

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
    });
}

fn start_local_server(settings: config::Settings) -> Result<SocketAddr> {
    let (addr_tx, addr_rx) = mpsc::sync_channel::<std::result::Result<SocketAddr, String>>(1);
    thread::Builder::new()
        .name("decfan-web".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(err) => {
                    let _ = addr_tx.send(Err(format!("cannot start async runtime: {err}")));
                    return;
                }
            };
            runtime.block_on(async move {
                let std_listener = match std::net::TcpListener::bind(("127.0.0.1", 0)) {
                    Ok(listener) => listener,
                    Err(err) => {
                        let _ = addr_tx.send(Err(format!("cannot bind local UI port: {err}")));
                        return;
                    }
                };
                let addr = match std_listener.local_addr() {
                    Ok(addr) => addr,
                    Err(err) => {
                        let _ = addr_tx.send(Err(format!("cannot read local UI address: {err}")));
                        return;
                    }
                };
                if let Err(err) = std_listener.set_nonblocking(true) {
                    let _ = addr_tx.send(Err(format!("cannot configure local UI socket: {err}")));
                    return;
                }
                let listener = match tokio::net::TcpListener::from_std(std_listener) {
                    Ok(listener) => listener,
                    Err(err) => {
                        let _ = addr_tx.send(Err(format!("cannot prepare local UI socket: {err}")));
                        return;
                    }
                };
                let _ = addr_tx.send(Ok(addr));
                if let Err(err) = web::serve(settings, listener, true).await {
                    eprintln!("error: {err}");
                }
            });
        })
        .map_err(|err| DecfanError::Config(format!("cannot start UI server thread: {err}")))?;

    addr_rx
        .recv()
        .map_err(|_| DecfanError::Config("local UI server stopped unexpectedly".to_string()))?
        .map_err(DecfanError::Config)
}

fn window_icon() -> Option<Icon> {
    Icon::from_rgba(ICON_RGBA.to_vec(), ICON_SIZE, ICON_SIZE).ok()
}

#[cfg(not(target_os = "linux"))]
fn build_webview<'a>(
    builder: WebViewBuilder<'a>,
    window: &'a tao::window::Window,
) -> Result<wry::WebView> {
    builder
        .build(window)
        .map_err(|err| DecfanError::Config(format!("cannot create webview: {err}")))
}

#[cfg(target_os = "linux")]
fn build_webview<'a>(
    builder: WebViewBuilder<'a>,
    window: &'a tao::window::Window,
) -> Result<wry::WebView> {
    use tao::platform::unix::WindowExtUnix;
    use wry::WebViewBuilderExtUnix;

    let vbox = window
        .default_vbox()
        .ok_or_else(|| DecfanError::Config("window has no default GTK container".to_string()))?;
    builder
        .build_gtk(vbox)
        .map_err(|err| DecfanError::Config(format!("cannot create webview: {err}")))
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn hide_console_if_owned() {
    use windows_sys::Win32::System::Console::{GetConsoleProcessList, GetConsoleWindow};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

    // SAFETY: both calls only query and hide the console attached to this
    // process. The PID buffer has room for two entries and its contents are
    // never read; the console is hidden only when it belongs solely to this
    // process (i.e. the executable was started without a parent shell).
    unsafe {
        let mut pids = [0u32; 2];
        let count = GetConsoleProcessList(pids.as_mut_ptr(), 2);
        if count == 1 {
            let hwnd = GetConsoleWindow();
            if !hwnd.is_null() {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}
