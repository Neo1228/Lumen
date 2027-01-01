//! The live device screen on the Mobile page: a worker attaches the chosen simulator or AVD
//! through the emulator service, streams screenshots and passes taps, typing and buttons on.
//! It runs only while the screen is on show.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError};
use std::time::{Duration, Instant};

use lumen_input::KeyInput;
use lumen_platform::emulator::{Backend, Device, Emulators, Live, Target};

use crate::PageKind;
use crate::State;

/// Time between the starts of two captures.
const FRAME_EVERY: Duration = Duration::from_millis(500);
/// Pause after a failed capture, so a broken tool is not hammered.
const RETRY_AFTER: Duration = Duration::from_secs(3);

/// One picture of the device screen.
#[derive(Clone, Debug)]
pub struct ScreenFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<Vec<u8>>,
    /// Counts up with every new picture.
    pub sequence: u64,
}

/// What the pane draws.
#[derive(Clone, Debug)]
pub struct EmulatorScreen<'a> {
    pub devices: &'a [Device],
    /// Name of the device being shown or started.
    pub device: Option<&'a str>,
    /// Starting: no picture yet.
    pub connecting: bool,
    /// Whether the device takes taps and typing (Android does, the iOS Simulator does not).
    pub input: bool,
    pub frame: Option<&'a ScreenFrame>,
    /// The tool's own explanation of the last failure.
    pub problem: Option<&'a str>,
}

#[derive(Debug)]
enum Command {
    Tap { x: f32, y: f32 },
    Text(String),
    Button(&'static str),
}

#[derive(Debug)]
enum Message {
    Connected { input: bool },
    Frame(ScreenFrame),
    Problem(String),
}

#[derive(Debug)]
struct EmulatorStream {
    name: String,
    /// Dropping it ends the worker.
    commands: Sender<Command>,
    messages: Receiver<Message>,
    input: bool,
    connecting: bool,
    /// Scenes have no worker: this keeps their channel open.
    _idle: Option<SyncSender<Message>>,
}

#[derive(Debug, Default)]
pub(crate) struct ScreenUi {
    shown: bool,
    stream: Option<EmulatorStream>,
    frame: Option<ScreenFrame>,
    problem: Option<String>,
    /// Test override for the emulator service.
    pub(crate) service: Option<Arc<Emulators>>,
    /// Where the picture was last laid out, in window coordinates: (x, y, width, height).
    placed: Cell<(f32, f32, f32, f32)>,
}

fn worker(
    service: Option<Arc<Emulators>>,
    data_dir: PathBuf,
    worktree: String,
    device: String,
    commands: &Receiver<Command>,
    messages: &SyncSender<Message>,
) {
    let service = service.unwrap_or_else(|| Arc::new(Emulators::new(&data_dir)));
    let connected = service
        .attach(Some(&device), &worktree, false)
        .and_then(|session| {
            service.connect(&Target {
                device: Some(&session.device),
                worktree: &worktree,
            })
        });
    let live = match connected {
        Ok(live) => live,
        Err(err) => {
            let _ = messages.send(Message::Problem(err.message));
            return;
        }
    };
    let input = live.backend() == Backend::Android;
    if messages.send(Message::Connected { input }).is_err() {
        return;
    }
    stream(&service, &live, commands, messages);
}

fn run(service: &Emulators, live: &Live, command: &Command, size: (u32, u32)) -> Option<String> {
    let done = match command {
        Command::Tap { x, y } => {
            let pixel = |at: f32, side: u32| {
                (at.clamp(0.0, 1.0) * side.saturating_sub(1) as f32).round() as u32
            };
            service.tap_on(live, pixel(*x, size.0), pixel(*y, size.1))
        }
        Command::Text(text) => service.type_into(live, text),
        Command::Button(name) => service.press_on(live, name),
    };
    done.err().map(|err| err.message)
}

fn stream(
    service: &Emulators,
    live: &Live,
    commands: &Receiver<Command>,
    messages: &SyncSender<Message>,
) {
    let mut sequence = 0u64;
    let mut size = (0u32, 0u32);
    let mut last = Vec::new();
    loop {
        let started = Instant::now();
        let mut pause = FRAME_EVERY;
        let message = match service.screenshot(live) {
            Ok(png) if png == last => None,
            Ok(png) => match lumen_editor::image_decode::decode_png(&png) {
                Ok(image) => {
                    sequence += 1;
                    size = (image.width, image.height);
                    last = png;
                    Some(Message::Frame(ScreenFrame {
                        width: image.width,
                        height: image.height,
                        rgba: Arc::new(image.rgba),
                        sequence,
                    }))
                }
                Err(err) => {
                    pause = RETRY_AFTER;
                    Some(Message::Problem(err.to_string()))
                }
            },
            Err(err) => {
                pause = RETRY_AFTER;
                Some(Message::Problem(err.message))
            }
        };
        if let Some(message) = message
            && messages.send(message).is_err()
        {
            return;
        }
        // Wait for the next capture; input is passed on as soon as it arrives, and a new
        // picture follows it at once.
        let wait = pause.saturating_sub(started.elapsed());
        let first = match commands.recv_timeout(wait) {
            Ok(command) => Some(command),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let mut next = first;
        while let Some(command) = next {
            if let Some(problem) = run(service, live, &command, size)
                && messages.send(Message::Problem(problem)).is_err()
            {
                return;
            }
            next = match commands.try_recv() {
                Ok(command) => Some(command),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            };
        }
    }
}

impl State {
    /// Whether the Mobile page shows the device screen instead of phone pairing.
    #[must_use]
    pub fn emulator_screen_shown(&self) -> bool {
        self.preview.emulator_screen.shown
    }

    /// Show or leave the device screen.
    pub fn show_emulator_screen(&mut self, shown: bool) {
        self.preview.emulator_screen.shown = shown;
        if shown {
            self.emulator_refresh();
        } else {
            self.emulator_screen_disconnect();
        }
    }

    #[must_use]
    pub fn emulator_screen(&self) -> EmulatorScreen<'_> {
        let ui = &self.preview.emulator_screen;
        EmulatorScreen {
            devices: self.emulator_devices(),
            device: ui.stream.as_ref().map(|stream| stream.name.as_str()),
            connecting: ui.stream.as_ref().is_some_and(|stream| stream.connecting),
            input: ui.stream.as_ref().is_some_and(|stream| stream.input),
            frame: ui.frame.as_ref(),
            problem: ui.problem.as_deref(),
        }
    }

    /// Show device `index` of the list, starting it when it is not running.
    pub fn emulator_screen_connect(&mut self, index: usize) {
        let Some(device) = self.emulator_devices().get(index).cloned() else {
            return;
        };
        self.emulator_screen_disconnect();
        // Unbounded: only the user's taps and keys go in.
        let (commands, command_rx) = mpsc::channel();
        // One picture in flight: the worker waits for the pane rather than piling frames up.
        let (message_tx, messages) = mpsc::sync_channel(1);
        let service = self.preview.emulator_screen.service.clone();
        let data_dir = self.host.data_dir.clone();
        let worktree = self.ws.cwd.to_string_lossy().into_owned();
        let id = device.id.clone();
        let spawned = std::thread::Builder::new()
            .name("lumen-emulator-screen".to_owned())
            .spawn(lumen_i18n::inherit(move || {
                worker(service, data_dir, worktree, id, &command_rx, &message_tx);
            }));
        match spawned {
            Ok(_) => {
                self.preview.emulator_screen.stream = Some(EmulatorStream {
                    name: device.name,
                    commands,
                    messages,
                    input: false,
                    connecting: true,
                    _idle: None,
                });
            }
            Err(err) => self.preview.emulator_screen.problem = Some(err.to_string()),
        }
    }

    /// Stop showing the device; it keeps running.
    pub fn emulator_screen_disconnect(&mut self) {
        let ui = &mut self.preview.emulator_screen;
        ui.stream = None;
        ui.frame = None;
        ui.problem = None;
    }

    fn emulator_send(&mut self, command: Command) {
        if let Some(stream) = self
            .preview
            .emulator_screen
            .stream
            .as_ref()
            .filter(|s| s.input)
        {
            self.preview.emulator_screen.problem = None;
            let _ = stream.commands.send(command);
        }
    }

    /// The view reports where it drew the picture, so a click can be placed on the device.
    pub fn report_emulator_screen(&self, x: f32, y: f32, width: f32, height: f32) {
        self.preview
            .emulator_screen
            .placed
            .set((x, y, width, height));
    }

    /// The picture was clicked: tap the device under the pointer.
    pub fn emulator_screen_click(&mut self) {
        let (x, y, width, height) = self.preview.emulator_screen.placed.get();
        let (px, py) = self.input().pointer;
        if width > 0.0 && height > 0.0 {
            self.emulator_screen_tap((px - x) / width, (py - y) / height);
        }
    }

    /// Tap at a point of the screen given as fractions from its top left.
    pub fn emulator_screen_tap(&mut self, x: f32, y: f32) {
        self.emulator_send(Command::Tap { x, y });
    }

    /// Press `home`, `back` or `recents`.
    pub fn emulator_screen_button(&mut self, name: &'static str) {
        self.emulator_send(Command::Button(name));
    }

    /// Keys on the device screen go to the device. True when the key was used.
    pub(crate) fn emulator_screen_key(&mut self, key: &KeyInput) -> bool {
        if !self.preview.emulator_screen.shown
            || !self
                .preview
                .emulator_screen
                .stream
                .as_ref()
                .is_some_and(|stream| stream.input)
        {
            return false;
        }
        let command = match key {
            KeyInput::Text(text) => Command::Text(text.clone()),
            KeyInput::Enter => Command::Button("enter"),
            KeyInput::Backspace => Command::Button("backspace"),
            KeyInput::Delete => Command::Button("forward_delete"),
            KeyInput::Left => Command::Button("dpad_left"),
            KeyInput::Right => Command::Button("dpad_right"),
            KeyInput::Up => Command::Button("dpad_up"),
            KeyInput::Down => Command::Button("dpad_down"),
            _ => return false,
        };
        self.emulator_send(command);
        true
    }

    /// Scenes: the screen of a running emulator, drawn without any tool.
    pub(crate) fn scene_emulator_screen(&mut self) {
        self.host.scene_fixed = true;
        self.open_mobile_page();
        self.show_emulator_screen(true);
        let (width, height) = (270u32, 570u32);
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let bar = y < 24 || y > height - 40;
                let tile = y > 60 && y % 90 < 66 && x % 66 > 14 && y < height - 90;
                let shade = match (bar, tile) {
                    (true, _) => [28, 30, 36],
                    (_, true) => [86, 132, 214],
                    _ => [236, 238, 242],
                };
                rgba.extend_from_slice(&[shade[0], shade[1], shade[2], 255]);
            }
        }
        // Unbounded: a scene has no worker, so nothing queues.
        let (commands, _) = mpsc::channel();
        let (idle, messages) = mpsc::sync_channel(1);
        self.preview.emulator_screen.frame = Some(ScreenFrame {
            width,
            height,
            rgba: Arc::new(rgba),
            sequence: 1,
        });
        self.preview.emulator_screen.stream = Some(EmulatorStream {
            name: "Pixel_9".to_owned(),
            commands,
            messages,
            input: true,
            connecting: false,
            _idle: Some(idle),
        });
    }

    /// Whether a device screen is streaming (keeps the tick loop polling).
    pub(crate) fn emulator_screen_active(&self) -> bool {
        self.preview.emulator_screen.stream.is_some()
    }

    /// Take new pictures and problems. True when the pane needs a repaint.
    pub(crate) fn poll_emulator_screen(&mut self) -> bool {
        if self.preview.emulator_screen.stream.is_none() {
            return false;
        }
        if self.pages.open != Some(PageKind::Mobile) {
            self.emulator_screen_disconnect();
            return true;
        }
        let ui = &mut self.preview.emulator_screen;
        let Some(stream) = &mut ui.stream else {
            return false;
        };
        let mut changed = false;
        let mut ended = false;
        loop {
            match stream.messages.try_recv() {
                Ok(Message::Connected { input }) => {
                    stream.input = input;
                    changed = true;
                }
                Ok(Message::Frame(frame)) => {
                    stream.connecting = false;
                    ui.frame = Some(frame);
                    changed = true;
                }
                Ok(Message::Problem(problem)) => {
                    stream.connecting = false;
                    ui.problem = Some(problem);
                    changed = true;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    ended = true;
                    break;
                }
            }
        }
        if ended {
            ui.stream = None;
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;
    use lumen_platform::emulator::{EmulatorSettings, RunOutput, Runner};
    use std::sync::Mutex;

    /// An 11 x 21 picture.
    const SCREEN: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 11, 0, 0, 0, 21, 8,
        6, 0, 0, 0, 144, 112, 20, 205, 0, 0, 0, 25, 73, 68, 65, 84, 120, 218, 99, 208, 8, 168, 248,
        79, 44, 102, 24, 85, 60, 170, 120, 84, 241, 128, 42, 6, 0, 101, 201, 190, 185, 55, 223,
        244, 28, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    /// One running Android emulator; records what it is told to do.
    #[derive(Debug, Default)]
    struct Phone {
        calls: Mutex<Vec<String>>,
    }

    impl Runner for Phone {
        fn run(
            &self,
            _program: &str,
            args: &[String],
            _timeout: Duration,
        ) -> std::io::Result<RunOutput> {
            let line = args.join(" ");
            if let Ok(mut calls) = self.calls.lock() {
                calls.push(line.clone());
            }
            let stdout = if line.starts_with("devices") {
                "List of devices attached\nemulator-5554 device model:Pixel\n".to_owned()
            } else if line.ends_with("emu avd name") {
                "Pixel_9\nOK\n".to_owned()
            } else if line == "-list-avds" {
                "Pixel_9\n".to_owned()
            } else {
                if line.contains(" pull ")
                    && let Some(local) = args.last()
                {
                    std::fs::write(local, SCREEN)?;
                }
                String::new()
            };
            Ok(RunOutput {
                code: Some(i32::from(args.first().is_some_and(|a| a == "simctl"))),
                stdout,
                ..RunOutput::default()
            })
        }

        fn spawn_detached(&self, _program: &str, _args: &[String]) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Phone {
        fn saw(&self, needle: &str) -> bool {
            self.calls
                .lock()
                .is_ok_and(|calls| calls.iter().any(|call| call.contains(needle)))
        }
    }

    fn until(state: &mut State, mut done: impl FnMut(&State) -> bool) {
        lumen_common::testutil::wait_for("the emulator screen", || {
            if done(state) {
                return true;
            }
            state.poll_emulator();
            state.poll_emulator_screen();
            false
        });
    }

    #[test]
    fn the_screen_streams_takes_input_and_stops_with_the_page() {
        let dir = TestDir::new("state-emulator-screen");
        let phone = Arc::new(Phone::default());
        let mut state =
            State::headless_with_data_dir(dir.to_path_buf(), crate::HeadlessRun::STORED);
        state.preview.emulator_screen.service = Some(Arc::new(Emulators::for_tests(
            Arc::clone(&phone) as Arc<dyn Runner>,
            &dir,
            EmulatorSettings::default(),
        )));
        state.open_mobile_page();
        state.show_emulator_screen(true);
        until(&mut state, |state| !state.emulator_devices().is_empty());
        let index = state
            .emulator_devices()
            .iter()
            .position(|device| device.name == "Pixel_9")
            .expect("the AVD is listed");
        state.emulator_screen_connect(index);
        until(&mut state, |state| state.emulator_screen().frame.is_some());
        let screen = state.emulator_screen();
        assert!(screen.input && !screen.connecting, "{screen:?}");
        assert_eq!(screen.frame.map(|f| (f.width, f.height)), Some((11, 21)));

        state.report_emulator_screen(100.0, 100.0, 220.0, 420.0);
        state.handle_pointer_move(210.0, 310.0);
        state.emulator_screen_click();
        state.handle_key(KeyInput::Text("hi there".into()));
        state.handle_key(KeyInput::Enter);
        state.emulator_screen_button("home");
        until(&mut state, |_| phone.saw("keyevent 3"));
        assert!(phone.saw("input tap 5 10"), "{:?}", phone.calls);
        assert!(phone.saw("input text"), "{:?}", phone.calls);
        assert!(phone.saw("keyevent 66"), "{:?}", phone.calls);

        state.close_open_page();
        state.poll_emulator_screen();
        assert!(!state.emulator_screen_active());
    }
}
