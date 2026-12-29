//! Open the iDRAC web console in the platform browser.

use std::process::Command;

use crate::error::Result;
use crate::i18n::{Lang, pick};

/// Open `url` in the default browser. On Linux without a graphical session,
/// or if no browser launcher is available, print the URL instead.
///
/// # Errors
/// This function is infallible on the supported platforms; the `Result` return
/// type is reserved for future launchers that may fail.
pub fn open_url(url: &str, lang: Lang) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let launched = Command::new("cmd")
            .args(["/C", "start", "", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .is_ok();
        if launched {
            println!(
                "{}{url}",
                pick(lang, "已在浏览器中打开 ", "Opened in browser: ")
            );
        } else {
            print_fallback(url, lang);
        }
    }

    #[cfg(target_os = "macos")]
    {
        if Command::new("open").arg(url).spawn().is_ok() {
            println!(
                "{}{url}",
                pick(lang, "已在浏览器中打开 ", "Opened in browser: ")
            );
        } else {
            print_fallback(url, lang);
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let has_display = std::env::var_os("DISPLAY").is_some_and(|value| !value.is_empty())
            || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty());
        if has_display && Command::new("xdg-open").arg(url).spawn().is_ok() {
            println!(
                "{}{url}",
                pick(lang, "已在浏览器中打开 ", "Opened in browser: ")
            );
        } else {
            print_fallback(url, lang);
        }
    }

    #[cfg(not(any(unix, windows)))]
    {
        print_fallback(url, lang);
    }

    Ok(())
}

fn print_fallback(url: &str, lang: Lang) {
    println!(
        "{}",
        match lang {
            Lang::Zh => format!("请在浏览器中打开 iDRAC 网页：{url}"),
            Lang::En => format!("Open the iDRAC web console in your browser: {url}"),
        }
    );
}

/// Build the iDRAC URL from the configured host.
#[must_use]
pub fn idrac_url(host: &str) -> String {
    let trimmed = host.trim().trim_end_matches('/');
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        format!("{trimmed}/")
    } else {
        format!("http://{trimmed}/")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_url() {
        assert_eq!(idrac_url("192.168.1.100"), "http://192.168.1.100/");
        assert_eq!(idrac_url("http://bmc/"), "http://bmc/");
    }
}
