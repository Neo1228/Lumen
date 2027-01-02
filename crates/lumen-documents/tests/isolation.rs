//! Small hostile files against a real helper process: each ends in a message within the time
//! limit, this process stays alive and small, and the helper is gone afterwards.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions and fixtures"
)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(unix)]
use lumen_common::isolate::for_tests::{Layer, take_away};
use lumen_common::isolate::for_tests::{linger_for, looks, token};
use lumen_documents::{
    Bitmap, Cancel, Error, Fault, MAX_SIDE, PageSize, TIME_LIMIT_SECONDS, fail_for_tests,
    helper_id, load_pdf, load_svg, use_helper_for_tests,
};

mod files;

fn dpi(dpi: u32) -> PageSize {
    PageSize {
        dpi,
        width: MAX_SIDE,
        height: MAX_SIDE,
    }
}

mod packed;
mod page;

use files::{file, stream};
use packed::{deflate, pictures};
use page::page;

/// What the app itself may grow by while a helper fails: both sides of the pipes, the fonts and
/// the test. The helpers reach for thousands of MiB.
const MAX_GROWTH: u64 = 300 * 1024 * 1024;

fn start() {
    use_helper_for_tests(env!("CARGO_BIN_EXE_lumen-document-helper").into());
}

/// True once `test` has run in a process of its own. Every test here needs one: each looks for
/// helpers left over and at how much this process grew, and some take a layer away, make helpers
/// linger or set the panic hook for good. `cargo test` would run them all in one.
fn alone(test: &str) -> bool {
    lumen_common::testutil::rerun_with_env(module_path!(), test, &[])
}

/// Run `decode` and check what every failure must leave behind.
fn ends<T>(decode: impl FnOnce(&Cancel) -> Result<T, Error>) -> Result<(), Error> {
    start();
    let before = lumen_common::testutil::peak_memory();
    let started = Instant::now();
    let result = decode(&Cancel::default()).map(|_| ());
    let took = started.elapsed();
    assert!(
        took < Duration::from_secs(u64::from(TIME_LIMIT_SECONDS) + 10),
        "took {took:?}"
    );
    let grown = lumen_common::testutil::peak_memory().saturating_sub(before);
    assert!(grown < MAX_GROWTH, "this process grew by {grown} bytes");
    assert_ne!(helper_id(), 0, "a helper did the work");
    gone();
    result
}

/// The command lines of the helpers of this process, the decoder inside a sandbox included.
fn helpers() -> Vec<String> {
    let mut command = if cfg!(windows) {
        // Windows shows no command lines this way; there the helper is one process.
        let mut command = lumen_common::proc::command("tasklist");
        command.args(["/NH", "/FI", &format!("PID eq {}", helper_id())]);
        command
    } else {
        let mut command = lumen_common::proc::command("ps");
        command.args(["-A", "-ww", "-o", "command="]);
        command
    };
    let out = command.output().expect("process list");
    let mark = if cfg!(windows) {
        helper_id().to_string()
    } else {
        token()
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| line.contains(&mark))
        .map(str::to_owned)
        .collect()
}

/// Wait for the helpers to be gone: another thread collects them. One that was not ended would
/// end by itself some time after its deadline, so this does not wait that long.
fn gone() {
    let end = Instant::now() + Duration::from_secs(8);
    while !helpers().is_empty() {
        assert!(Instant::now() < end, "still there: {:?}", helpers());
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn first_page(data: Vec<u8>, cancel: &Cancel) -> Result<Bitmap, Error> {
    let page = load_pdf(data, cancel)?.render(1, dpi(72), cancel)?;
    Ok((*page.bitmap).clone())
}

fn svg(body: &str) -> Vec<u8> {
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{body}</svg>"#)
        .into_bytes()
}

fn first_drawing(data: Vec<u8>, cancel: &Cancel) -> Result<Bitmap, Error> {
    load_svg(data, [0; 3], 10, cancel).map(|(_, bitmap)| bitmap)
}

/// A page that draws the picture with this dictionary and body.
fn picture(dictionary: &str, body: &[u8]) -> Vec<u8> {
    let dictionary = format!("/ColorSpace /DeviceGray /BitsPerComponent 1 {dictionary}");
    pictures(&[(dictionary, body)])
}

fn fax(columns: &str) -> Vec<u8> {
    picture(
        &format!(
            "/Width 1 /Height 40000000 /Filter /CCITTFaxDecode \
             /DecodeParms << /K -1 /{columns} 2000000000 >>"
        ),
        b"\x00\x10\x01\x00\x10\x01",
    )
}

#[test]
fn a_fax_picture_of_enormous_rows() {
    if alone("a_fax_picture_of_enormous_rows") {
        return;
    }
    for columns in ["Columns", "Col#75mns"] {
        let decoded = ends(|cancel| first_page(fax(columns), cancel));
        assert_eq!(decoded, Err(Error::Memory), "{columns}");
    }
}

#[test]
fn a_pattern_with_an_enormous_transform() {
    if alone("a_pattern_with_an_enormous_transform") {
        return;
    }
    let pattern = r##"<pattern id="p" width="1" height="1" patternUnits="userSpaceOnUse"
        patternTransform="scale(500000000)"><rect width="1" height="1"/></pattern>"##;
    let fill = r##"<rect width="10" height="10" fill="url(#p)"/>"##;
    let refused = ends(|cancel| first_drawing(svg(&format!("{pattern}{fill}")), cancel));
    assert_eq!(refused, Err(Error::TooLarge), "seen beforehand");
    // Behind more shapes than are looked at beforehand.
    let many = r#"<path d="M0 0h1v1"/>"#.repeat(100_001);
    let drawn = ends(|cancel| first_drawing(svg(&format!("{pattern}{many}{fill}")), cancel));
    assert_eq!(drawn, Err(Error::Memory));
}

#[test]
fn a_chain_of_masks() {
    if alone("a_chain_of_masks") {
        return;
    }
    let masks: String = (1..200_000)
        .map(|at| {
            format!(
                r##"<mask id="m{at}" mask="url(#m{})"><path d="M0 0h1v1"/></mask>"##,
                at + 1
            )
        })
        .collect();
    let body = format!(r##"{masks}<rect width="9" height="9" mask="url(#m1)"/>"##);
    let result = ends(|cancel| first_drawing(svg(&body), cancel));
    assert_eq!(result, Err(Error::TooLarge));
}

#[test]
fn a_page_packed_three_times() {
    if alone("a_page_packed_three_times") {
        return;
    }
    // A block that ends at a byte can be repeated: 4 GiB of zeros without packing 4 GiB.
    let mut block = Vec::with_capacity(1 << 16);
    flate2::Compress::new(flate2::Compression::best(), false)
        .compress_vec(&vec![0; 1 << 20], &mut block, flate2::FlushCompress::Full)
        .expect("compress");
    let mut once = vec![0x78, 0x01];
    once.extend(block.repeat(4096));
    let hex: String = deflate(&once).iter().map(|b| format!("{b:02x}")).collect();
    let data = file(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R >>".to_vec(),
        stream(
            "/Filter [/ASCIIHexDecode /FlateDecode /FlateDecode]",
            hex.as_bytes(),
        ),
    ]);
    assert!(data.len() < 1 << 20, "{} bytes", data.len());
    let result = ends(|cancel| first_page(data, cancel));
    assert_eq!(result, Err(Error::Memory));
}

#[test]
fn forms_that_double_fifty_times() {
    if alone("forms_that_double_fifty_times") {
        return;
    }
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R \
          /Resources << /XObject << /X 5 0 R >> >> >>"
            .to_vec(),
        stream("", b"/X Do"),
    ];
    objects.extend((5..54).map(|at| {
        let dictionary = format!(
            "/Type /XObject /Subtype /Form /BBox [0 0 100 100] \
             /Resources << /XObject << /X {} 0 R >> >>",
            at + 1
        );
        stream(&dictionary, b"/X Do /X Do")
    }));
    objects.push(stream(
        "/Type /XObject /Subtype /Form /BBox [0 0 100 100]",
        b"",
    ));
    let result = ends(|cancel| first_page(file(&objects), cancel));
    assert_eq!(result, Err(Error::Timeout));
}

#[test]
fn patterns_that_double_forty_times() {
    if alone("patterns_that_double_forty_times") {
        return;
    }
    let mut body = String::new();
    for at in 0..40 {
        let fill = if at == 0 {
            "red".to_owned()
        } else {
            format!("url(#p{})", at - 1)
        };
        body.push_str(&format!(
            r##"<pattern id="p{at}" width="4" height="4" patternUnits="userSpaceOnUse">
                <rect width="2" height="4" fill="{fill}"/>
                <rect x="2" width="2" height="4" fill="{fill}"/></pattern>"##
        ));
    }
    body.push_str(r##"<rect width="10" height="10" fill="url(#p39)"/>"##);
    let result = ends(|cancel| first_drawing(svg(&body), cancel));
    assert_eq!(result, Err(Error::Timeout));
}

#[test]
fn a_bilevel_picture_whose_own_header_is_enormous() {
    if alone("a_bilevel_picture_whose_own_header_is_enormous") {
        return;
    }
    // A page information segment: 65535 by 65535 pixels.
    let mut body = vec![0, 0, 0, 0, 48, 0, 1, 0, 0, 0, 19];
    for number in [65_535_u32, 65_535, 0, 0] {
        body.extend(number.to_be_bytes());
    }
    body.extend([0, 0, 0]);
    let data = picture("/Width 1 /Height 1 /Filter /JBIG2Decode", &body);
    let result = ends(|cancel| first_page(data, cancel));
    assert_eq!(result, Err(Error::Memory));
}

#[test]
fn each_limit_ends_the_helper_and_has_its_own_message() {
    if alone("each_limit_ends_the_helper_and_has_its_own_message") {
        return;
    }
    for (fault, expected) in [
        (Fault::LargeMemory, Error::Memory),
        (Fault::SmallMemory, Error::Memory),
        (Fault::Recursion, Error::TooDeep),
    ] {
        let result = ends(|cancel| fail_for_tests(fault, 0, cancel));
        assert_eq!(result, Err(expected), "{fault:?}");
    }
}

#[test]
fn an_endless_decode_ends_at_the_deadline_or_when_it_is_given_up() {
    if alone("an_endless_decode_ends_at_the_deadline_or_when_it_is_given_up") {
        return;
    }
    let result = ends(|cancel| fail_for_tests(Fault::Endless, 0, cancel));
    assert_eq!(result, Err(Error::Timeout));
    let cancel = Cancel::default();
    let started = Instant::now();
    let decode = std::thread::spawn({
        let cancel = cancel.clone();
        move || fail_for_tests(Fault::Endless, 0, &cancel)
    });
    // The sandbox starts first and the decoder inside it a moment later. Windows has no sandbox.
    lumen_common::testutil::wait_for("the decoder itself to run", || {
        helpers()
            .iter()
            .any(|line| !line.contains("sandbox-exec") && !line.contains("bwrap"))
    });
    cancel.cancel();
    assert_eq!(decode.join().expect("joined"), Err(Error::Cancelled));
    assert!(started.elapsed() < Duration::from_secs(5));
    gone();
}

#[test]
fn a_panic_in_the_helper_is_no_crash_of_the_app_and_says_nothing_of_the_document() {
    if alone("a_panic_in_the_helper_is_no_crash_of_the_app_and_says_nothing_of_the_document") {
        return;
    }
    static PANICKED: AtomicBool = AtomicBool::new(false);
    std::panic::set_hook(Box::new(|_| PANICKED.store(true, Ordering::Relaxed)));
    let result = ends(|cancel| fail_for_tests(Fault::Panic, 0, cancel));
    let _ = std::panic::take_hook();
    assert!(
        !PANICKED.load(Ordering::Relaxed),
        "a crash report is written from this hook"
    );
    assert_eq!(result, Err(Error::Broken));
}

/// What a helper can reach, with a port of this process to connect to.
#[cfg(unix)]
fn reached() -> String {
    start();
    let server = std::net::TcpListener::bind("127.0.0.1:0").expect("port");
    let port = server.local_addr().expect("port").port();
    fail_for_tests(Fault::Reach, port.into(), &Cancel::default()).expect("an answer")
}

/// Windows has no safe wrapper for either layer; there nothing of this is held.
#[cfg(unix)]
#[test]
fn a_helper_reaches_no_file_no_network_and_no_process() {
    if alone("a_helper_reaches_no_file_no_network_and_no_process") {
        return;
    }
    assert_eq!(reached(), "");
}

#[cfg(unix)]
#[test]
fn its_own_limits_hold_without_the_sandbox() {
    if alone("its_own_limits_hold_without_the_sandbox") {
        return;
    }
    take_away(Layer::Sandbox);
    assert_eq!(reached(), "");
}

#[cfg(unix)]
#[test]
fn the_sandbox_holds_without_the_limits() {
    if alone("the_sandbox_holds_without_the_limits") {
        return;
    }
    take_away(Layer::Limits);
    let required = lumen_common::proc::login_env::var_os("LUMEN_REQUIRE_SANDBOX")
        .is_some_and(|value| value == "1");
    if matches!(
        lumen_common::sandbox::support(),
        lumen_common::sandbox::Support::Unavailable(_)
    ) && !required
    {
        return;
    }
    // A process inside bubblewrap is as confined as the helper.
    let inside = if cfg!(target_os = "macos") {
        ""
    } else {
        "process "
    };
    assert_eq!(reached(), inside);
}

#[cfg(unix)]
#[test]
fn without_both_layers_a_helper_reaches_everything() {
    if alone("without_both_layers_a_helper_reaches_everything") {
        return;
    }
    take_away(Layer::Limits);
    take_away(Layer::Sandbox);
    assert_eq!(
        reached(),
        "file network process ",
        "so the tests above can fail"
    );
}

/// A process that is stuck in the kernel outlives its kill.
#[test]
fn a_helper_that_does_not_go_holds_nobody_up() {
    if alone("a_helper_that_does_not_go_holds_nobody_up") {
        return;
    }
    start();
    linger_for(Duration::from_secs(60));
    for _ in 0..2 {
        let started = Instant::now();
        let result = fail_for_tests(Fault::Panic, 0, &Cancel::default());
        assert_eq!(result, Err(Error::Broken));
        assert!(started.elapsed() < Duration::from_secs(10));
    }
    // Both places are taken by helpers that are not gone. The next one gives up in the end.
    let started = Instant::now();
    let result = fail_for_tests(Fault::Panic, 0, &Cancel::default());
    assert_eq!(result, Err(Error::Unavailable));
    assert!(started.elapsed() < Duration::from_secs(u64::from(TIME_LIMIT_SECONDS) + 5));
}

/// What the watch of a helper's memory is worth: how often it is looked at.
#[test]
fn a_helper_is_looked_at_every_few_milliseconds() {
    if alone("a_helper_is_looked_at_every_few_milliseconds") {
        return;
    }
    start();
    let cancel = Cancel::default();
    let decode = std::thread::spawn({
        let cancel = cancel.clone();
        move || fail_for_tests(Fault::Endless, 0, &cancel)
    });
    lumen_common::testutil::wait_for("the first look", || looks() > 0);
    // The best of a few: a busy machine makes any single one longer.
    let each = (0..8)
        .map(|_| {
            let (before, started) = (looks(), Instant::now());
            std::thread::sleep(Duration::from_millis(300));
            let count = u32::try_from(looks() - before).expect("few");
            started.elapsed() / count.max(1)
        })
        .min()
        .expect("measured");
    cancel.cancel();
    assert_eq!(decode.join().expect("joined"), Err(Error::Cancelled));
    eprintln!("one look every {each:?}");
    // On hosted Windows a sleep of 1 ms took 1.5 ms, and a wait with a limit of 1 ms, which
    // follows the system's clock, 11 ms.
    let most = Duration::from_millis(if cfg!(windows) { 5 } else { 10 });
    assert!(each < most, "one look every {each:?}");
}

/// The crash reports of helpers in the home folder of the account. `HOME` may name another
/// one: the system does not ask it.
#[cfg(target_os = "macos")]
fn crash_reports() -> usize {
    let user = lumen_common::proc::command("/usr/bin/id")
        .arg("-un")
        .output();
    let user = String::from_utf8(user.expect("id").stdout).expect("a name");
    let record = lumen_common::proc::command("/usr/bin/dscl")
        .args([
            ".",
            "-read",
            &format!("/Users/{}", user.trim()),
            "NFSHomeDirectory",
        ])
        .output()
        .expect("dscl");
    let record = String::from_utf8(record.stdout).expect("a path");
    let home = record
        .trim()
        .strip_prefix("NFSHomeDirectory: ")
        .expect("a home folder");
    let folder = std::path::Path::new(home).join("Library/Logs/DiagnosticReports");
    std::fs::read_dir(&folder)
        .unwrap_or_else(|err| panic!("{}: {err}", folder.display()))
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            name.to_string_lossy().starts_with("lumen-document-helper")
        })
        .count()
}

/// The system writes its crash reports some time after the crash.
#[cfg(target_os = "macos")]
const REPORT_TAKES: Duration = Duration::from_secs(8);

#[cfg(target_os = "macos")]
#[test]
fn a_helper_that_aborts_leaves_no_crash_report() {
    if alone("a_helper_that_aborts_leaves_no_crash_report") {
        return;
    }
    let before = crash_reports();
    for (fault, expected) in [
        (Fault::LargeMemory, Error::Memory),
        (Fault::Recursion, Error::TooDeep),
    ] {
        let result = ends(|cancel| fail_for_tests(fault, 0, cancel));
        assert_eq!(result, Err(expected));
    }
    std::thread::sleep(REPORT_TAKES);
    assert_eq!(crash_reports(), before);
}

/// The control of the test above. It adds a file to the person's own folder, so it does nothing
/// unless `LUMEN_LEAVE_CRASH_REPORT=1` asks for it.
#[cfg(target_os = "macos")]
#[test]
fn when_asked_a_helper_that_aborts_with_a_signal_leaves_one_crash_report() {
    if alone("when_asked_a_helper_that_aborts_with_a_signal_leaves_one_crash_report") {
        return;
    }
    let asked = lumen_common::proc::login_env::var_os("LUMEN_LEAVE_CRASH_REPORT");
    if asked.is_none_or(|value| value != "1") {
        return;
    }
    take_away(Layer::QuietAbort);
    let before = crash_reports();
    let result = ends(|cancel| fail_for_tests(Fault::LargeMemory, 0, cancel));
    assert_eq!(result, Err(Error::Memory));
    let end = Instant::now() + 4 * REPORT_TAKES;
    while crash_reports() == before && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(crash_reports(), before + 1);
}

#[test]
fn ordinary_documents_are_drawn_with_fonts_from_the_app() {
    if alone("ordinary_documents_are_drawn_with_fonts_from_the_app") {
        return;
    }
    start();
    lumen_documents::set_font_source(lumen_render::document_fonts);
    let painted = |bitmap: &Bitmap| bitmap.rgba.chunks(4).filter(|p| p[3] > 0).count();
    let text = r#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40">
        <text x="4" y="30" font-size="28">Lumen KO</text></svg>"#;
    let text = text.replace("KO", "\u{d55c}\u{ae00}");
    // More at once than may run: the others wait for their turn.
    let drawings: Vec<_> = (0..6)
        .map(|_| {
            let text = text.clone();
            std::thread::spawn(|| {
                load_svg(text.into(), [0; 3], 240, &Cancel::default()).expect("drawn")
            })
        })
        .collect();
    for drawing in drawings {
        let (document, bitmap) = drawing.join().expect("joined");
        assert_eq!(document.size(), (120, 40));
        assert_eq!((bitmap.width, bitmap.height), (240, 80));
        assert!(painted(&bitmap) > 400, "{}", painted(&bitmap));
    }
    let words = b"BT /F1 24 Tf 10 40 Td (Lumen reads PDF) Tj ET";
    let document = load_pdf(page("0 0 200 100", words), &Cancel::default()).expect("opens");
    assert_eq!((document.pages, document.version), (1, "1.7"));
    let drawn = document
        .render(1, dpi(144), &Cancel::default())
        .expect("drawn");
    assert_eq!((drawn.bitmap.width, drawn.dpi), (400, 144));
    let dark = drawn.bitmap.rgba.chunks(4).filter(|p| p[0] < 128).count();
    assert!(dark > 200, "{dark}");
}
