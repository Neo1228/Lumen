//! The phone page's approval flow in a real headless Chrome at a phone viewport: pairing from the
//! QR link, Approve held until the end of the request was on screen, and the answer the computer
//! receives. Run with `LUMEN_CHROME_E2E=1 cargo test -p lumen-companion --test phone_page_e2e --
//! --ignored`; `scripts/real-tools.sh` also sets `LUMEN_TEST_REAL_HOST=1`, which browser discovery
//! needs (`LUMEN_BROWSER` names one that is not in a usual place).

use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use lumen_common::proc::login_env;
use lumen_companion::pwa::{CompanionConfig, publish_approval_content, start, take_approvals};
use lumen_integrations::browser::{CdpClient, find_browser, list_pages};
use serde_json::{Value, json};

const WIDTH: u32 = 390;
const HEIGHT: u32 = 844;
const WAIT: Duration = Duration::from_secs(20);

fn text(err: impl std::fmt::Display) -> String {
    err.to_string()
}

/// A scratch folder, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(tag: &str) -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!("lumen-phone-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("workspace")).map_err(text)?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One headless browser and its tab, driven over the DevTools protocol. Killed on drop.
struct Phone {
    child: Child,
    page: Option<CdpClient>,
}

impl Drop for Phone {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Phone {
    fn open(profile: &std::path::Path) -> Result<Self, String> {
        let browser = find_browser().ok_or("no Chrome-family browser; set LUMEN_BROWSER")?;
        let child = lumen_common::proc::command(browser)
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--headless=new",
                "--remote-debugging-port=0",
                "--no-first-run",
                "--password-store=basic",
                "--use-mock-keychain",
                "--lang=en-US",
                "--accept-lang=en-US",
                "about:blank",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(text)?;
        // Owns the child from here, so every early return still kills it.
        let mut phone = Self { child, page: None };
        let deadline = Instant::now() + WAIT;
        let (port, page) = loop {
            let port = std::fs::read_to_string(profile.join("DevToolsActivePort"))
                .ok()
                .and_then(|t| t.lines().next()?.trim().parse::<u16>().ok());
            if let Some(port) = port
                && let Ok(pages) = list_pages(port)
                && let Some(page) = pages.into_iter().next()
            {
                break (port, page);
            }
            if Instant::now() > deadline {
                return Err("Chrome opened no DevTools page".to_owned());
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        phone.page = Some(CdpClient::connect_url(&page.ws_url, port).map_err(text)?);
        phone.call(
            "Emulation.setDeviceMetricsOverride",
            json!({"width": WIDTH, "height": HEIGHT, "deviceScaleFactor": 3, "mobile": true}),
        )?;
        phone.call(
            "Emulation.setTouchEmulationEnabled",
            json!({"enabled": true}),
        )?;
        Ok(phone)
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let page = self.page.as_mut().ok_or("not connected")?;
        page.call(method, params).map_err(text)
    }

    fn eval(&mut self, expression: &str) -> Result<Value, String> {
        let result = self.call(
            "Runtime.evaluate",
            json!({"expression": expression, "returnByValue": true, "awaitPromise": true}),
        )?;
        if result.get("exceptionDetails").is_some() {
            return Err(format!("{expression}: {result}"));
        }
        Ok(result["result"]["value"].clone())
    }

    fn holds(&mut self, expression: &str) -> Result<bool, String> {
        Ok(self.eval(expression)?.as_bool() == Some(true))
    }

    fn wait_for(&mut self, expression: &str) -> Result<(), String> {
        let deadline = Instant::now() + WAIT;
        loop {
            // A navigation can tear the context down between two polls.
            if self.holds(expression).unwrap_or(false) {
                return Ok(());
            }
            if Instant::now() > deadline {
                let page = self.eval("location.pathname + ' | ' + document.body.innerText")?;
                let page: String = page.to_string().chars().take(600).collect();
                return Err(format!("never true: {expression}; page: {page}"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Let layout and the page's IntersectionObserver report before reading a button's state.
    fn settle(&mut self) -> Result<(), String> {
        self.eval(
            "new Promise((done) => requestAnimationFrame(() => setTimeout(() => done(true), 300)))",
        )?;
        Ok(())
    }

    /// A finger on the middle of the element, as a phone would deliver it.
    fn tap(&mut self, selector: &str) -> Result<(), String> {
        let point = self.eval(&format!(
            "(() => {{ const el = document.querySelector('{selector}'); \
             el.scrollIntoView({{ block: 'center' }}); const r = el.getBoundingClientRect(); \
             return [r.x + r.width / 2, r.y + r.height / 2]; }})()"
        ))?;
        self.call(
            "Input.dispatchTouchEvent",
            json!({"type": "touchStart", "touchPoints": [{"x": point[0], "y": point[1]}]}),
        )?;
        self.call(
            "Input.dispatchTouchEvent",
            json!({"type": "touchEnd", "touchPoints": []}),
        )?;
        Ok(())
    }

    /// Swipe up until the bottom of the page is on screen.
    fn swipe_to_end(&mut self) -> Result<(), String> {
        for _ in 0..20 {
            if self.holds("innerHeight + scrollY >= document.documentElement.scrollHeight - 2")? {
                return self.settle();
            }
            let distance = self.eval("document.documentElement.scrollHeight")?;
            self.call(
                "Input.synthesizeScrollGesture",
                json!({
                    "x": WIDTH / 2,
                    "y": HEIGHT / 2,
                    "yDistance": -distance.as_f64().unwrap_or(10_000.0),
                    "speed": 100_000,
                    "gestureSourceType": "touch",
                }),
            )?;
        }
        Err("swiping never reached the end of the page".to_owned())
    }
}

const APPROVE: &str = "#approvals [data-approve]";
const DISABLED: &str = "document.querySelector('#approvals [data-approve]').disabled";
const END_BELOW_THE_SCREEN: &str =
    "document.querySelector('#approvals [data-approve]').getBoundingClientRect().top > innerHeight";

/// Serve `state` to a phone paired through the QR link, with the request on its screen.
fn phone_with_request(
    dir: &Scratch,
    state: &Value,
) -> Result<(lumen_companion::pwa::CompanionServer, Phone), String> {
    std::fs::write(dir.0.join("companion-state.json"), state.to_string()).map_err(text)?;
    let server = start(CompanionConfig {
        bind: "127.0.0.1:0".to_owned(),
        data_dir: dir.0.clone(),
        workspace: dir.0.join("workspace"),
        insecure_http: false,
        tls_proxy: false,
    })?;
    let mut phone = Phone::open(&dir.0.join("profile"))?;
    let link = server.with_pairing_secret(&server.pair_url());
    phone.call("Page.navigate", json!({"url": link}))?;
    phone.wait_for(&format!(
        "location.pathname === '/' && !!document.querySelector('{APPROVE}')"
    ))?;
    assert!(
        phone.holds("innerWidth === 390 && navigator.maxTouchPoints > 0")?,
        "the phone viewport is in effect"
    );
    Ok((server, phone))
}

fn opted_in() -> bool {
    login_env::var("LUMEN_CHROME_E2E").as_deref() == Ok("1")
}

#[test]
#[ignore = "needs an installed Chrome and LUMEN_CHROME_E2E=1"]
fn real_headless_chrome_e2e_phone_approves_only_after_reading_to_the_end() -> Result<(), String> {
    if !opted_in() {
        return Ok(());
    }
    let dir = Scratch::new("read")?;
    let lines = |count: usize| -> String {
        let body: String = (0..count)
            .map(|n| format!("+added line {n:05}\n"))
            .collect();
        format!("@@ -0,0 +1,{count} @@ big.txt\n{body}")
    };
    // Larger than the state carries, so the page shows the start and fetches the rest in parts.
    publish_approval_content(&dir.0, 3, &lines(4_500))?;
    let state = json!({"approvals": [{
        "id": 3, "tool": "write_file", "detail": "write_file big.txt",
        "diff": lines(200), "diff_truncated": true,
        "headline": "Edits big.txt", "undo": "no", "why": "Asks first.",
    }]});
    let (server, mut phone) = phone_with_request(&dir, &state)?;

    assert!(phone.holds(END_BELOW_THE_SCREEN)?, "longer than one screen");
    assert!(phone.holds(&format!(
        "document.querySelector('{APPROVE}').textContent === 'Approve'"
    ))?);
    // The summary is read first, above the details.
    assert!(phone.holds(
        "document.querySelector('#approvals .ask-summary').innerText.split('\\n').join('|') === \
         \"Edits big.txt|Can't be undone|Asks first.\" && \
         !!(document.querySelector('#approvals .ask-summary').compareDocumentPosition(\
         document.querySelector('#approvals .diff')) & Node.DOCUMENT_POSITION_FOLLOWING)"
    )?);
    // The end of what is on screen is not the end of the change: more has to be loaded.
    phone.swipe_to_end()?;
    assert!(phone.holds(DISABLED)?, "the change is not all there yet");
    let mut parts = 0;
    while phone.holds("!!document.querySelector('#approvals [data-more]')")? {
        assert!(phone.holds(DISABLED)?, "disabled before part {parts}");
        let before = phone.eval("document.querySelector('#approvals').textContent.length")?;
        phone.tap("#approvals [data-more]")?;
        phone.wait_for(&format!(
            "document.querySelector('#approvals').textContent.length > {before}"
        ))?;
        parts += 1;
        assert!(parts < 10, "the parts never end");
    }
    assert!(parts > 1, "the change came in parts: {parts}");
    phone.settle()?;
    assert!(
        phone.holds(END_BELOW_THE_SCREEN)?,
        "the last part is unread"
    );
    assert!(phone.holds(DISABLED)?, "loaded is not read");
    assert!(take_approvals(&dir.0).is_empty());

    phone.swipe_to_end()?;
    phone.wait_for(&format!("!{DISABLED}"))?;
    phone.tap(APPROVE)?;
    phone.wait_for(&format!("!document.querySelector('{APPROVE}')"))?;
    assert_eq!(take_approvals(&dir.0), [(3, "approve".to_owned())]);
    server.stop();
    Ok(())
}

#[test]
#[ignore = "needs an installed Chrome and LUMEN_CHROME_E2E=1"]
fn real_headless_chrome_e2e_phone_names_what_it_cannot_show() -> Result<(), String> {
    if !opted_in() {
        return Ok(());
    }
    let dir = Scratch::new("unseen")?;
    let rows: Vec<String> = (0..80).map(|n| format!("Binary file, block {n}")).collect();
    let state = json!({"approvals": [{
        "id": 3, "tool": "write_file", "detail": "write_file logo.png",
        "unseen": [{"path": "logo.png", "rows": rows}],
    }]});
    let (server, mut phone) = phone_with_request(&dir, &state)?;

    assert!(phone.holds(&format!(
        "document.querySelector('{APPROVE}').textContent === 'Approve without viewing logo.png'"
    ))?);
    assert!(phone.holds(END_BELOW_THE_SCREEN)?, "longer than one screen");
    assert!(phone.holds(DISABLED)?, "what is listed is read first");
    phone.swipe_to_end()?;
    phone.wait_for(&format!("!{DISABLED}"))?;
    phone.tap(APPROVE)?;
    phone.wait_for(&format!("!document.querySelector('{APPROVE}')"))?;
    // The server takes it only because the page said the file was not viewed.
    assert_eq!(take_approvals(&dir.0), [(3, "approve".to_owned())]);
    server.stop();
    Ok(())
}
