//! Glue between the pure session machine and the machine it runs on: every
//! input goes through `Controller::input`, and the commands the session
//! returns are carried out, in order, by one executor thread.

use flowlocal_core::format::initial_prompt;
use flowlocal_core::pipeline::{self, Completed, Transcript};
use flowlocal_core::session::{Command, Config, Input, Session, Sound, State};
use flowlocal_core::settings::{resolve_device, Settings};
use flowlocal_core::store::Store;
use flowlocal_engine::{join_pieces, quiet_cut, Engine, PIECE_MAX, PIECE_MIN, SAMPLE_RATE};
use serde_json::json;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

use crate::audio::{self, Recorder};
use crate::hotkeys::{self, Key};
use crate::macos::{self, CommandV, MacPasteboard, MicAccess, Pasteboard};

pub struct Controller {
    pub app: AppHandle,
    pub store: Mutex<Store>,
    pub settings: RwLock<Settings>,
    pub data_dir: PathBuf,
    session: Mutex<Session>,
    engine: Mutex<Option<Engine>>,
    engine_loading: AtomicBool,
    /// When the model was last needed; it leaves memory after `model_unload_secs`.
    engine_used: Mutex<Instant>,
    recorder: Recorder,
    permissions_ok: AtomicBool,
    secure_input: AtomicBool,
    /// Bit 1: Accessibility missing; bit 2: Microphone missing.
    missing: AtomicU8,
    commands: Mutex<Sender<Command>>,
    started: Instant,
    /// The output was unmuted when dictation began and this app muted it.
    muted_by_us: AtomicBool,
}

/// What the pieces transcribed while the key was held.
#[derive(Debug, Default)]
struct Done {
    texts: Vec<String>,
    /// 16 kHz samples covered by `texts`, from the start of the recording.
    consumed: usize,
    language: Option<String>,
}

/// The thread transcribing pieces of the current recording.
struct Pieces {
    stop: Option<Sender<()>>,
    handle: JoinHandle<Done>,
}

impl Pieces {
    fn stop(&mut self) {
        self.stop.take();
    }

    fn finish(mut self) -> Done {
        self.stop();
        self.handle.join().unwrap_or_default()
    }
}

pub fn epoch_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The model leaves memory only when loaded, with an active limit, with no
/// dictation in progress, and unused for the whole limit.
fn should_unload(loaded: bool, idle: bool, unused_for: Duration, limit: Option<Duration>) -> bool {
    match limit {
        Some(limit) => loaded && idle && unused_for >= limit,
        None => false,
    }
}

/// Makes macOS ask for the microphone; a no-op once it was answered.
pub fn ask_microphone() {
    if audio::input_is_file() || macos::microphone_access() != MicAccess::NotAsked {
        return;
    }
    macos::request_microphone();
}

impl Controller {
    pub fn start(app: AppHandle, store: Store, data_dir: PathBuf) -> Arc<Controller> {
        let settings = Settings::load(&store).unwrap_or_default();
        let preload = settings.model_unload_secs == 0;
        let onboarding_completed = settings.onboarding_completed;
        let (tx, rx) = channel();
        let controller = Arc::new(Controller {
            app,
            store: Mutex::new(store),
            settings: RwLock::new(settings),
            data_dir,
            session: Mutex::new(Session::new()),
            engine: Mutex::new(None),
            engine_loading: AtomicBool::new(false),
            engine_used: Mutex::new(Instant::now()),
            recorder: Recorder::spawn(),
            permissions_ok: AtomicBool::new(false),
            secure_input: AtomicBool::new(macos::secure_input_enabled()),
            missing: AtomicU8::new(0),
            commands: Mutex::new(tx),
            started: Instant::now(),
            muted_by_us: AtomicBool::new(false),
        });
        controller.refresh_permissions();
        if onboarding_completed {
            if !macos::accessibility_granted() {
                macos::request_accessibility();
            }
            ask_microphone();
        }
        eprintln!("flowlocal: accessibility {}, microphone {:?}", macos::accessibility_granted(), macos::microphone_access());
        controller.sync_recorder();
        if preload {
            controller.clone().ensure_engine();
        }
        controller.clone().spawn_executor(rx);
        controller.clone().spawn_ticker();
        controller.clone().spawn_keys();
        controller
    }

    pub fn state(&self) -> State {
        self.session.lock().unwrap_or_else(|e| e.into_inner()).state()
    }

    pub fn permissions_ok(&self) -> bool {
        self.permissions_ok.load(Ordering::Relaxed)
    }

    pub fn secure_input(&self) -> bool {
        self.secure_input.load(Ordering::Relaxed)
    }

    /// The grants still missing, by name, for the hub's notice.
    pub fn missing_permissions(&self) -> Vec<&'static str> {
        let missing = self.missing.load(Ordering::Relaxed);
        let mut names = Vec::new();
        if missing & 1 != 0 {
            names.push("accessibility");
        }
        if missing & 2 != 0 {
            names.push("microphone");
        }
        names
    }

    fn emit_notice(&self, code: &str, message: &str, level: &str) {
        let _ = self.app.emit(
            "session:notice",
            json!({ "code": code, "message": message, "level": level }),
        );
    }

    pub fn sync_recorder(&self) {
        let (always_on, saved) = {
            let s = self.settings.read().unwrap_or_else(|e| e.into_inner());
            (s.always_on_microphone, s.microphone.clone())
        };
        let device = if !always_on || saved == flowlocal_core::settings::AUTO_DEVICE {
            None
        } else {
            resolve_device(&saved, &audio::devices().names)
        };
        self.recorder.configure(always_on, device);
    }

    fn model_idle(&self) -> Option<Duration> {
        if let Ok(secs) = std::env::var("FLOWLOCAL_MODEL_IDLE_SECS").ok().and_then(|s| s.parse::<u64>().ok()).ok_or(()) {
            return (secs > 0).then(|| Duration::from_secs(secs));
        }
        let secs = self.settings.read().unwrap_or_else(|e| e.into_inner()).model_unload_secs;
        (secs > 0).then(|| Duration::from_secs(secs))
    }

    /// Returns whether permissions changed.
    pub fn refresh_permissions(&self) -> bool {
        let mic = audio::input_is_file() || macos::microphone_access() == MicAccess::Granted;
        let missing = u8::from(!macos::accessibility_granted()) | (u8::from(!mic) << 1);
        self.permissions_ok.store(missing == 0, Ordering::Relaxed);
        self.missing.swap(missing, Ordering::Relaxed) != missing
    }

    fn refresh_secure_input(&self) -> bool {
        let active = macos::secure_input_enabled();
        self.secure_input.swap(active, Ordering::Relaxed) != active
    }

    /// Feeds one input to the session; true when a key event must be dropped.
    pub fn input(&self, input: Input) -> bool {
        if input == Input::PttDown && !self.permissions_ok() {
            self.emit_notice("permissions_missing", "Grant Microphone and Accessibility to dictate", "error");
            return false;
        }
        let (outcome, before, after) = {
            let settings = self.settings.read().unwrap_or_else(|e| e.into_inner());
            let cfg = Config {
                permissions_ok: self.permissions_ok(),
                sounds: settings.sounds,
                mute_while_dictating: settings.mute_while_dictating,
                activation: settings.shortcut_activation,
            };
            let mut session = self.session.lock().unwrap_or_else(|e| e.into_inner());
            let before = session.state();
            let outcome = session.handle(input, self.started.elapsed().as_millis() as u64, &cfg);
            (outcome, before, session.state())
        };
        let tx = self.commands.lock().unwrap_or_else(|e| e.into_inner());
        for command in outcome.commands {
            let _ = tx.send(command);
        }
        drop(tx);
        if before != after {
            let entering_capture = matches!(after, State::Recording | State::Locked)
                && !matches!(before, State::Recording | State::Locked);
            if entering_capture {
                crate::windows::place_flowbar(&self.app);
            }
            let _ = self.app.emit("session:state", json!({ "state": after, "level": 0 }));
        }
        outcome.consumed
    }

    fn spawn_executor(self: Arc<Self>, rx: Receiver<Command>) {
        std::thread::Builder::new()
            .name("flowlocal-executor".into())
            .spawn(move || {
                let mut recording = false;
                let mut held: Option<Vec<f32>> = None;
                let mut pieces: Option<Pieces> = None;
                let mut focused_app: Option<String> = None;
                for command in rx {
                    match command {
                        Command::PlaySound(sound) => self.play(sound),
                        Command::MuteOutput => {
                            std::thread::sleep(Duration::from_millis(130));
                            if macos::output_muted() == Some(false) && macos::set_output_muted(true) {
                                self.muted_by_us.store(true, Ordering::Relaxed);
                            }
                        }
                        Command::RestoreOutput => {
                            if self.muted_by_us.swap(false, Ordering::Relaxed) {
                                macos::set_output_muted(false);
                            }
                        }
                        Command::StartCapture => {
                            self.clone().ensure_engine();
                            held = None;
                            focused_app = macos::frontmost_bundle_id();
                            let (saved, always_on) = {
                                let s = self.settings.read().unwrap_or_else(|e| e.into_inner());
                                (s.microphone.clone(), s.always_on_microphone)
                            };
                            let device = if saved == flowlocal_core::settings::AUTO_DEVICE {
                                None
                            } else {
                                resolve_device(&saved, &audio::devices().names)
                            };
                            if let Some(mut old) = pieces.take() {
                                old.stop();
                            }
                            match self.recorder.start(device, always_on) {
                                Ok(()) => {
                                    recording = true;
                                    pieces = Some(self.spawn_pieces());
                                }
                                Err(e) => {
                                    eprintln!("flowlocal: could not open the microphone: {e}");
                                    self.emit_notice("no_microphone", "Could not open microphone", "error");
                                }
                            }
                        }
                        Command::HoldCapture => {
                            held = Some(if recording { self.recorder.stop() } else { Vec::new() });
                            recording = false;
                            if let Some(p) = pieces.as_mut() {
                                p.stop();
                            }
                        }
                        Command::FinishCapture => {
                            let released = Instant::now();
                            let samples = if recording { self.recorder.stop() } else { held.take().unwrap_or_default() };
                            recording = false;
                            let app = focused_app.take();
                            let me = self.clone();
                            let current = pieces.take();
                            std::thread::spawn(move || me.transcribe(samples, current, app, released));
                        }
                        Command::DiscardCapture => {
                            if recording {
                                self.recorder.stop();
                                recording = false;
                            }
                            held = None;
                            if let Some(mut p) = pieces.take() {
                                p.stop();
                            }
                        }
                    }
                }
            })
            .expect("executor thread");
    }

    fn play(&self, sound: Sound) {
        let name = match sound {
            Sound::Start => "start",
            Sound::Stop => "stop",
            Sound::Paste => "paste",
        };
        let path = self.data_dir.join("sounds").join(format!("{name}.wav"));
        let _ = self.app.run_on_main_thread(move || {
            macos::play_file(&path.to_string_lossy());
        });
    }

    fn spawn_pieces(self: &Arc<Self>) -> Pieces {
        let (stop, stopped) = channel::<()>();
        let me = self.clone();
        let handle = std::thread::Builder::new()
            .name("flowlocal-pieces".into())
            .spawn(move || me.transcribe_pieces(&stopped))
            .expect("pieces thread");
        Pieces { stop: Some(stop), handle }
    }

    /// Every `PIECE_MAX` of new audio, transcribes up to its quietest pause.
    /// Multi-language setups re-detect per piece so code-switching works.
    fn transcribe_pieces(&self, stopped: &Receiver<()>) -> Done {
        let mut done = Done::default();
        let mut pending: Vec<f32> = Vec::new();
        let languages = self.settings.read().unwrap_or_else(|e| e.into_inner()).languages.clone();
        let mut prompt: Option<String> = None;
        while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(Duration::from_millis(400)) {
            pending.extend(self.recorder.peek(done.consumed + pending.len()));
            if pending.len() < PIECE_MAX {
                continue;
            }
            let engine = self.engine.lock().unwrap_or_else(|e| e.into_inner());
            let Some(engine) = engine.as_ref() else { continue };
            let prompt = prompt.get_or_insert_with(|| {
                self.store.lock().unwrap_or_else(|e| e.into_inner()).entries().map(|e| initial_prompt(&e)).unwrap_or_default()
            });
            let cut = quiet_cut(&pending, PIECE_MIN, PIECE_MAX);
            let codes = languages.codes();
            match engine.transcribe_rest(&pending[..cut], &codes, prompt) {
                Ok(out) => {
                    if !out.text.is_empty() {
                        done.texts.push(out.text);
                    }
                    if out.language.is_some() {
                        done.language = out.language;
                    }
                }
                Err(e) => {
                    eprintln!("flowlocal: piece failed: {e}");
                    break;
                }
            }
            *self.engine_used.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
            pending.drain(..cut);
            done.consumed += cut;
        }
        done
    }

    fn transcribe(self: Arc<Self>, samples: Vec<f32>, pieces: Option<Pieces>, app: Option<String>, released: Instant) {
        let done = pieces.map(Pieces::finish).unwrap_or_default();
        let pasted = match self.transcribe_and_paste(&samples, done, app, released) {
            Ok(pasted) => pasted,
            Err(e) => {
                eprintln!("flowlocal: dictation failed: {e}");
                self.emit_notice("transcription_failed", "Transcription failed", "error");
                false
            }
        };
        self.input(Input::ProcessingDone { pasted });
    }

    fn transcribe_and_paste(&self, samples: &[f32], done: Done, app: Option<String>, released: Instant) -> Result<bool, String> {
        if samples.is_empty() {
            return Ok(false);
        }
        if audio::is_digital_silence(samples) {
            self.emit_notice("microphone_silent", "Microphone sent no audio (muted?)", "warning");
            return Ok(false);
        }
        let rest = samples.get(done.consumed..).unwrap_or_default();
        let (languages, fuzzy_dictionary) = {
            let s = self.settings.read().unwrap_or_else(|e| e.into_inner());
            (s.languages.clone(), s.fuzzy_dictionary)
        };
        let codes = languages.codes();
        let prompt = {
            let store = self.store.lock().unwrap_or_else(|e| e.into_inner());
            initial_prompt(&store.entries().map_err(|e| e.code().to_string())?)
        };
        let deadline = Instant::now() + Duration::from_secs(60);
        let output = loop {
            let engine = self.engine.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(engine) = engine.as_ref() {
                let output = if done.texts.is_empty() {
                    engine.transcribe(rest, &codes, &prompt)
                } else {
                    engine.transcribe_rest(rest, &codes, &prompt)
                };
                *self.engine_used.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
                break output?;
            }
            drop(engine);
            if Instant::now() > deadline {
                return Err("the speech model is not loaded".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        let mut texts = done.texts;
        texts.push(output.text);
        let raw_text = join_pieces(&texts);
        let language = output.language.or(done.language);
        let latency_ms = released.elapsed().as_millis() as i64;

        let id = uuid::Uuid::new_v4().to_string();
        let store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let audio_path = store.audio_dir().join(format!("{id}.wav"));
        let audio_path = match audio::write_wav(&audio_path, samples) {
            Ok(()) => Some(audio_path.to_string_lossy().into_owned()),
            Err(e) => {
                eprintln!("flowlocal: could not keep the audio: {e}");
                None
            }
        };
        let transcript = Transcript {
            id: Some(id),
            raw_text,
            language,
            duration_ms: (samples.len() as i64 * 1000) / SAMPLE_RATE as i64,
            app,
            audio_path,
            latency_ms: Some(latency_ms),
        };
        let mut clipboard = MacPasteboard::new(self.app.clone());
        let mut keys = CommandV { receipt_tracked: true };
        let done = pipeline::complete_with_options(
            &store,
            &mut clipboard,
            &mut keys,
            transcript,
            epoch_ms(),
            fuzzy_dictionary,
        )
        .map_err(|e| e.code().to_string())?;
        drop(store);
        match done {
            Completed::Pasted(dictation) => {
                let _ = self.app.emit("dictation:saved", json!({ "id": dictation.id }));
                Ok(true)
            }
            Completed::Empty => Ok(false),
        }
    }

    pub fn shutdown(&self) {
        if self.muted_by_us.swap(false, Ordering::Relaxed) {
            macos::set_output_muted(false);
        }
        if let Ok(mut engine) = self.engine.try_lock() {
            *engine = None;
        }
    }

    pub fn ensure_engine(self: Arc<Self>) {
        *self.engine_used.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
        if self.model_loaded() || self.engine_loading.swap(true, Ordering::Relaxed) {
            return;
        }
        std::thread::spawn(move || {
            flowlocal_engine::silence_logs();
            match Engine::load(&flowlocal_engine::default_model_path()) {
                Ok(engine) => *self.engine.lock().unwrap_or_else(|e| e.into_inner()) = Some(engine),
                Err(e) => {
                    eprintln!("flowlocal: could not load the speech model: {e}");
                    self.emit_notice("model_load_failed", "Speech model missing or failed to load", "error");
                }
            }
            self.engine_loading.store(false, Ordering::Relaxed);
        });
    }

    fn unload_idle_engine(&self) {
        let idle_for = self.engine_used.lock().unwrap_or_else(|e| e.into_inner()).elapsed();
        let Ok(mut engine) = self.engine.try_lock() else { return };
        if should_unload(engine.is_some(), self.state() == State::Idle, idle_for, self.model_idle()) {
            *engine = None;
        }
    }

    pub fn model_loaded(&self) -> bool {
        self.engine.lock().map(|e| e.is_some()).unwrap_or(false)
    }

    fn spawn_ticker(self: Arc<Self>) {
        std::thread::Builder::new()
            .name("flowlocal-ticker".into())
            .spawn(move || {
                let mut n: u64 = 0;
                loop {
                    std::thread::sleep(Duration::from_millis(33));
                    n += 1;
                    let state = self.state();
                    if matches!(state, State::Recording | State::Locked) {
                        let _ = self.app.emit("session:level", self.recorder.level());
                    }
                    if state != State::Idle {
                        self.input(Input::Tick);
                    }
                    crate::windows::update_flowbar_hit_area(&self.app, state);
                    if n % 30 == 0 {
                        self.unload_idle_engine();
                        let perms_changed = self.refresh_permissions();
                        let sec_changed = self.refresh_secure_input();
                        if perms_changed || sec_changed {
                            let _ = self.app.emit("settings:changed", ());
                        }
                    }
                }
            })
            .expect("ticker thread");
    }

    fn spawn_keys(self: Arc<Self>) {
        std::thread::Builder::new()
            .name("flowlocal-keys".into())
            .spawn(move || {
                loop {
                    let me = self.clone();
                    let ptt_down = AtomicBool::new(false);
                    let space_taken = AtomicBool::new(false);
                    let installed = hotkeys::run_tap(move |kind, keycode, flags| {
                        let ptt = me.settings.read().unwrap_or_else(|e| e.into_inner()).ptt_key;
                        match hotkeys::classify(kind, keycode, flags, ptt) {
                            Some(Key::PttDown) => {
                                if !ptt_down.swap(true, Ordering::Relaxed) {
                                    me.input(Input::PttDown);
                                }
                                false
                            }
                            Some(Key::PttUp) => {
                                if ptt_down.swap(false, Ordering::Relaxed) {
                                    me.input(Input::PttUp);
                                }
                                false
                            }
                            Some(Key::Space) => {
                                if me.input(Input::Space) {
                                    space_taken.store(true, Ordering::Relaxed);
                                }
                                space_taken.load(Ordering::Relaxed)
                            }
                            Some(Key::SpaceUp) => space_taken.swap(false, Ordering::Relaxed),
                            Some(Key::Esc) => me.input(Input::Esc),
                            Some(Key::PasteLast) => {
                                let me = me.clone();
                                std::thread::spawn(move || {
                                    let store = me.store.lock().unwrap_or_else(|e| e.into_inner());
                                    let mut clipboard = MacPasteboard::new(me.app.clone());
                                    let mut keys = CommandV { receipt_tracked: true };
                                    let _ = pipeline::paste_last(&store, &mut clipboard, &mut keys);
                                });
                                true
                            }
                            Some(Key::CopyLast) => {
                                let store = me.store.lock().unwrap_or_else(|e| e.into_inner());
                                let _ = pipeline::copy_last(&store, &mut Pasteboard);
                                true
                            }
                            Some(Key::ShortcutUp) => true,
                            None => false,
                        }
                    });
                    if installed {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
            })
            .expect("keys thread");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_unloads_when_idle() {
        let limit = Some(Duration::from_secs(120));
        assert!(should_unload(true, true, Duration::from_secs(120), limit));
        assert!(should_unload(true, true, Duration::from_secs(600), limit));
        assert!(!should_unload(true, true, Duration::from_secs(119), limit));
        assert!(!should_unload(true, false, Duration::from_secs(600), limit), "a dictation is in progress");
        assert!(!should_unload(false, true, Duration::from_secs(600), limit), "nothing to unload");
        assert!(!should_unload(true, true, Duration::from_secs(9_999), None), "never unload when disabled");
    }
}
