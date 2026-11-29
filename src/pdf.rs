//! Reveal.js print mode, driven by a private, temporary Chromium instance.
//! No browser driver, external server, shell, or disabled sandbox is required.
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::{
    env,
    ffi::OsString,
    fs,
    net::{Ipv4Addr, SocketAddrV4, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tungstenite::{Message, WebSocket};
use url::Url;

const START_TIMEOUT: Duration = Duration::from_secs(20);
const LAYOUT_TIMEOUT: Duration = Duration::from_secs(45);
const COMMAND_TIMEOUT: Duration = Duration::from_secs(45);

const READY_SCRIPT: &str = r#"
    document.addEventListener('pdf-ready', () => {
        window.__slidownPdfReady = true;
    }, true);
"#;

const CHECK_READY: &str = r#"
    Boolean(window.__slidownPdfReady &&
        document.documentElement.classList.contains('reveal-print') &&
        document.querySelector('.reveal .slides .pdf-page') &&
        (!document.fonts || document.fonts.status === 'loaded') &&
        Array.from(document.querySelectorAll('.pdf-page img'))
            .every(img => !img.src || img.complete || img.loading === 'lazy'))
"#;

fn executable(name: &std::ffi::OsStr) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.components().count() > 1 || path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths).map(|dir| dir.join(path)).find(|p| p.is_file())
}

fn find_browser() -> Result<PathBuf, String> {
    if let Some(value) = env::var_os("SLIDOWN_CHROMIUM") {
        return executable(&value).ok_or_else(|| {
            format!("SLIDOWN_CHROMIUM is not an executable path: {}", Path::new(&value).display())
        });
    }
    ["chromium", "chromium-browser", "google-chrome", "google-chrome-stable", "chrome"]
        .into_iter()
        .map(OsString::from)
        .find_map(|name| executable(&name))
        .ok_or_else(|| "PDF export requires Chromium or Google Chrome. On Arch, install chromium. Alternatively set SLIDOWN_CHROMIUM to the browser executable.".into())
}

struct Browser(Child);

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Browser {
    fn start(profile: &Path, log: &Path) -> Result<Self, String> {
        let browser = find_browser()?;
        let stderr = fs::File::create(log).map_err(|error| error.to_string())?;
        let child = Command::new(browser)
            .args([
                "--headless",
                "--remote-debugging-address=127.0.0.1",
                "--remote-debugging-port=0",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-background-networking",
                "--window-size=1280,900",
            ])
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(stderr))
            .spawn()
            .map_err(|error| format!("Could not start Chromium: {error}"))?;
        Ok(Self(child))
    }

    fn endpoint(&mut self, profile: &Path, log: &Path) -> Result<(u16, String), String> {
        let deadline = Instant::now() + START_TIMEOUT;
        while Instant::now() < deadline {
            if let Ok(data) = fs::read_to_string(profile.join("DevToolsActivePort")) {
                let mut lines = data.lines();
                if let (Some(port), Some(path)) = (lines.next(), lines.next()) {
                    if let Ok(port) = port.parse::<u16>() {
                        if path.starts_with("/devtools/browser/") {
                            return Ok((port, path.to_owned()));
                        }
                    }
                }
            }
            if let Some(status) = self.0.try_wait().map_err(|error| error.to_string())? {
                let log = fs::read_to_string(log).unwrap_or_default();
                return Err(format!("Chromium exited before opening DevTools ({status}): {log}"));
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err("Chromium did not open its local DevTools endpoint in time.".into())
    }
}

struct Cdp {
    socket: WebSocket<TcpStream>,
    next_id: u64,
}

impl Cdp {
    fn connect(port: u16, path: &str) -> Result<Self, String> {
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let stream = TcpStream::connect_timeout(&address.into(), START_TIMEOUT)
            .map_err(|error| format!("Could not connect to Chromium: {error}"))?;
        stream.set_read_timeout(Some(COMMAND_TIMEOUT)).map_err(|e| e.to_string())?;
        stream.set_write_timeout(Some(COMMAND_TIMEOUT)).map_err(|e| e.to_string())?;
        let (socket, _) = tungstenite::client(format!("ws://127.0.0.1:{port}{path}"), stream)
            .map_err(|error| format!("Chromium DevTools handshake failed: {error}"))?;
        Ok(Self { socket, next_id: 0 })
    }

    fn call(&mut self, method: &str, params: Value, session: Option<&str>) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        let mut request = json!({"id": id, "method": method, "params": params});
        if let Some(session) = session {
            request["sessionId"] = json!(session);
        }
        self.socket.send(Message::Text(request.to_string().into()))
            .map_err(|error| format!("{method}: {error}"))?;
        let deadline = Instant::now() + COMMAND_TIMEOUT;
        while Instant::now() < deadline {
            let message = self.socket.read().map_err(|error| format!("{method}: {error}"))?;
            match message {
                Message::Text(text) => {
                    let response: Value = serde_json::from_str(text.as_ref()).map_err(|e| e.to_string())?;
                    if response["id"].as_u64() != Some(id) {
                        continue; // asynchronous events
                    }
                    if let Some(error) = response.get("error") {
                        return Err(format!("{method}: {error}"));
                    }
                    return Ok(response["result"].clone());
                }
                Message::Close(_) => return Err("Chromium closed the DevTools connection.".into()),
                _ => {}
            }
        }
        Err(format!("{method}: Chromium did not respond in time."))
    }
}

pub fn print(html: &str) -> Result<Vec<u8>, String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let input = temp.path().join("presentation.html");
    let profile = temp.path().join("chromium-profile");
    let log = temp.path().join("chromium.log");
    fs::write(&input, html).map_err(|error| error.to_string())?;
    let mut url = Url::from_file_path(&input).map_err(|_| "Invalid presentation file path")?;
    // Reveal's query settings take precedence over presentation metadata.
    // Reveal's print view builds pages in horizontal/vertical reading order.
    url.set_query(Some("print-pdf&showNotes=false&pdfSeparateFragments=false"));

    let mut browser = Browser::start(&profile, &log)?;
    let (port, endpoint) = browser.endpoint(&profile, &log)?;
    let mut cdp = Cdp::connect(port, &endpoint)?;

    let target = cdp.call("Target.createTarget", json!({"url": "about:blank"}), None)?;
    let target_id = target["targetId"].as_str().ok_or("Chromium did not return a target")?;
    let session = cdp.call("Target.attachToTarget", json!({"targetId": target_id, "flatten": true}), None)?;
    let session_id = session["sessionId"].as_str().ok_or("Chromium did not return a session")?;
    let session = Some(session_id);
    cdp.call("Page.enable", json!({}), session)?;
    // Subscribe before navigation so a fast local presentation cannot race us.
    cdp.call("Page.addScriptToEvaluateOnNewDocument", json!({"source": READY_SCRIPT}), session)?;
    let navigation = cdp.call("Page.navigate", json!({"url": url.as_str()}), session)?;
    if let Some(error) = navigation["errorText"].as_str() {
        return Err(format!("Could not open presentation for printing: {error}"));
    }

    let deadline = Instant::now() + LAYOUT_TIMEOUT;
    loop {
        if Instant::now() >= deadline {
            return Err("Reveal.js did not finish its PDF layout in time. Check presentation assets and scripts.".into());
        }
        // During navigation the original JS context may disappear; retry until
        // the new document has emitted its pdf-ready event.
        if let Ok(result) = cdp.call("Runtime.evaluate", json!({
            "expression": CHECK_READY, "returnByValue": true
        }), session) {
            if result["result"]["value"].as_bool() == Some(true) {
                break;
            }
        }
        thread::sleep(Duration::from_millis(100));
    }

    let result = cdp.call("Page.printToPDF", json!({
        "printBackground": true,
        "preferCSSPageSize": true,
        "displayHeaderFooter": false,
        "marginTop": 0,
        "marginBottom": 0,
        "marginLeft": 0,
        "marginRight": 0
    }), session)?;
    let encoded = result["data"].as_str().ok_or("Chromium returned no PDF")?;
    let pdf = STANDARD.decode(encoded).map_err(|error| format!("Invalid PDF response: {error}"))?;
    if !pdf.starts_with(b"%PDF-") {
        return Err("Chromium did not produce a valid PDF header.".into());
    }
    // Close the temporary browser gracefully when possible; Drop handles any
    // failure and ensures the child is reaped before the profile is removed.
    let _ = cdp.call("Browser.close", json!({}), None);
    Ok(pdf)
}


#[cfg(test)]
mod screen_tests {
    use super::*;
    use crate::{render, theme_draft::Draft, themes};

    // Exercise the real Reveal.js screen layout, not just the generated
    // markup or print mode. A 400px viewport previously switched to scroll.
    #[test]
    fn narrow_theme_preview_shows_bands_logo_and_selected_base() {
        if env::var("SLIDOWN_TEST_PDF").as_deref() != Ok("1") { return; }
        let temp = tempfile::tempdir().unwrap();
        let library = themes::Library::new(temp.path().join("themes"));
        library.ensure_directory().unwrap();
        fs::write(library.root().join("logo.svg"),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="80" height="20"><rect width="80" height="20" fill="blue"/></svg>"#).unwrap();
        let source = temp.path().join("deck.md");
        fs::write(&source, "# First\n\nHello.\n\n# Second\n\nWorld.\n").unwrap();
        let mut draft = Draft::new("night");
        draft.chrome.header.left = "HEADERMARK".into();
        draft.chrome.header.logo = "logo.svg".into();
        draft.chrome.footer.right = "FOOTERMARK {slide}/{total}".into();
        let html = render::generate_theme_preview(&source, &draft.css().unwrap(), &library).unwrap().html;
        let input = temp.path().join("preview.html");
        fs::write(&input, html).unwrap();
        let profile = temp.path().join("chromium-profile");
        let log = temp.path().join("chromium.log");
        let mut browser = Browser::start(&profile, &log).unwrap();
        let (port, endpoint) = browser.endpoint(&profile, &log).unwrap();
        let mut cdp = Cdp::connect(port, &endpoint).unwrap();
        let target = cdp.call("Target.createTarget", json!({"url":"about:blank"}), None).unwrap();
        let target = cdp.call("Target.attachToTarget",
            json!({"targetId":target["targetId"],"flatten":true}), None).unwrap();
        let session = target["sessionId"].as_str();
        cdp.call("Page.enable", json!({}), session).unwrap();
        cdp.call("Emulation.setDeviceMetricsOverride",
            json!({"width":400,"height":650,"deviceScaleFactor":1,"mobile":false}), session).unwrap();
        cdp.call("Page.navigate", json!({"url": Url::from_file_path(input).unwrap().as_str()}), session).unwrap();
        let expression = r#"
            (() => {
                if (!window.Reveal || !Reveal.isReady()) return null;
                const screen = document.querySelector('.slidown-chrome-screen');
                const visible = el => {
                    if (!el || !el.getClientRects().length || getComputedStyle(el).visibility === 'hidden') return false;
                    const r = el.getBoundingClientRect();
                    return r.width > 0 && r.height > 0 && r.left >= -1 && r.right <= innerWidth + 1 &&
                        r.top >= -1 && r.bottom <= innerHeight + 1;
                };
                const header = screen && screen.querySelector('.slidown-header');
                const footer = screen && screen.querySelector('.slidown-footer');
                const logo = header && header.querySelector('img');
                return {
                    scroll: Reveal.isScrollView(),
                    background: getComputedStyle(document.body).backgroundColor,
                    header: visible(header) && header.textContent.includes('HEADERMARK'),
                    footer: visible(footer) && footer.textContent.includes('FOOTERMARK 1/2'),
                    logo: visible(logo) && logo.complete && logo.naturalWidth > 0
                };
            })()
        "#;
        let deadline = Instant::now() + LAYOUT_TIMEOUT;
        let mut observed = Value::Null;
        while Instant::now() < deadline {
            if let Ok(result) = cdp.call("Runtime.evaluate",
                json!({"expression":expression,"returnByValue":true}), session) {
                observed = result["result"]["value"].clone();
                if observed["header"] == true && observed["footer"] == true && observed["logo"] == true {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(observed, json!({
            "scroll":false, "background":"rgb(17, 17, 17)",
            "header":true, "footer":true, "logo":true
        }));
        let changed = cdp.call("Runtime.evaluate", json!({
            "expression":"Reveal.slide(1,0); document.querySelector('.slidown-chrome-screen .slidown-footer').textContent.includes('FOOTERMARK 2/2')",
            "returnByValue":true
        }), session).unwrap();
        assert_eq!(changed["result"]["value"], true);
        let _ = cdp.call("Browser.close", json!({}), None);
    }
}
