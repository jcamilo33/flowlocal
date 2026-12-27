//! Dictation session state machine. Pure: time and configuration come in,
//! commands for the shell (capture, sound, mute) come out.

use crate::settings::ShortcutActivation;
use serde::Serialize;

/// Shortest press that counts as a dictation.
pub const MIN_HOLD_MS: u64 = 300;
/// How long a cancelled recording can still be recovered with Undo.
pub const UNDO_WINDOW_MS: u64 = 5_000;
/// Safety stop for a stuck key. Not a quota: the next dictation starts normally.
pub const MAX_RECORDING_MS: u64 = 60 * 60 * 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Idle,
    Recording,
    Locked,
    Processing,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// Push-to-talk key went down.
    PttDown,
    /// Push-to-talk key went up.
    PttUp,
    /// Space pressed (the shell reports it whether or not push-to-talk is held).
    Space,
    Esc,
    /// Flow Bar confirm button.
    Confirm,
    /// Flow Bar cancel button.
    Cancel,
    Undo,
    /// Periodic clock tick from the shell.
    Tick,
    /// Transcription finished; `pasted` says whether text reached the focused app.
    ProcessingDone { pasted: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Start,
    Stop,
    Paste,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    StartCapture,
    /// Stop the microphone but keep the samples: the user may still Undo.
    HoldCapture,
    /// Stop the microphone if it is running and transcribe what was captured.
    FinishCapture,
    /// Stop the microphone if it is running and drop the samples.
    DiscardCapture,
    MuteOutput,
    RestoreOutput,
    PlaySound(Sound),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub permissions_ok: bool,
    pub sounds: bool,
    pub mute_while_dictating: bool,
    pub activation: ShortcutActivation,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub commands: Vec<Command>,
    /// The key event must not reach the focused app.
    pub consumed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QueuedStart {
    /// Key was pressed during Processing and may still be held.
    Held { pressed_at: u64 },
    /// Toggle or short tap queued during Processing: start locked once idle.
    Locked { pressed_at: u64 },
}

#[derive(Debug)]
pub struct Session {
    state: State,
    ptt_held: bool,
    started_at: u64,
    cancelled_at: u64,
    queued: Option<QueuedStart>,
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Session { state: State::Idle, ptt_held: false, started_at: 0, cancelled_at: 0, queued: None }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn handle(&mut self, input: Input, now_ms: u64, cfg: &Config) -> Outcome {
        let mut out = Outcome::default();
        match input {
            Input::PttDown => {
                self.ptt_held = true;
                match self.state {
                    State::Idle if cfg.permissions_ok => {
                        self.start(now_ms, cfg, &mut out);
                        if cfg.activation == ShortcutActivation::Toggle {
                            self.state = State::Locked;
                        }
                    }
                    State::Locked => self.finish(cfg, &mut out),
                    State::Processing if cfg.permissions_ok => {
                        // Queue a press during Processing so consecutive dictations never drop.
                        self.queued = match (cfg.activation, self.queued) {
                            (ShortcutActivation::Toggle, Some(_)) => None,
                            (ShortcutActivation::Toggle, None) => Some(QueuedStart::Locked { pressed_at: now_ms }),
                            (ShortcutActivation::HoldOrToggle, Some(QueuedStart::Locked { .. })) => None,
                            _ => Some(QueuedStart::Held { pressed_at: now_ms }),
                        };
                    }
                    _ => {}
                }
            }
            Input::PttUp => {
                self.ptt_held = false;
                if self.state == State::Recording {
                    let held_ms = now_ms.saturating_sub(self.started_at);
                    if held_ms >= MIN_HOLD_MS {
                        self.finish(cfg, &mut out);
                    } else if cfg.activation == ShortcutActivation::HoldOrToggle {
                        self.state = State::Locked;
                    } else {
                        self.leave_capture(cfg, &mut out);
                        out.commands.push(Command::DiscardCapture);
                        self.state = State::Idle;
                    }
                } else if self.state == State::Processing {
                    self.queued = match (cfg.activation, self.queued) {
                        (ShortcutActivation::HoldOrToggle, Some(QueuedStart::Held { pressed_at })) => {
                            if now_ms.saturating_sub(pressed_at) < MIN_HOLD_MS {
                                Some(QueuedStart::Locked { pressed_at })
                            } else {
                                None
                            }
                        }
                        (ShortcutActivation::PushToTalk, Some(QueuedStart::Held { .. })) => None,
                        (_, other) => other,
                    };
                }
            }
            Input::Space => {
                if self.state == State::Recording && self.ptt_held {
                    self.state = State::Locked;
                    out.consumed = true;
                }
            }
            Input::Esc | Input::Cancel => {
                if matches!(self.state, State::Recording | State::Locked) {
                    self.leave_capture(cfg, &mut out);
                    out.commands.push(Command::HoldCapture);
                    self.state = State::Cancelled;
                    self.cancelled_at = now_ms;
                    out.consumed = true;
                } else if self.state == State::Processing && self.queued.is_some() {
                    self.queued = None;
                    out.consumed = true;
                }
            }
            Input::Confirm => {
                if self.state == State::Locked {
                    self.finish(cfg, &mut out);
                }
            }
            Input::Undo => {
                if self.state == State::Cancelled
                    && now_ms.saturating_sub(self.cancelled_at) <= UNDO_WINDOW_MS
                {
                    out.commands.push(Command::FinishCapture);
                    self.state = State::Processing;
                }
            }
            Input::Tick => match self.state {
                State::Cancelled if now_ms.saturating_sub(self.cancelled_at) > UNDO_WINDOW_MS => {
                    out.commands.push(Command::DiscardCapture);
                    self.state = State::Idle;
                }
                State::Recording | State::Locked if now_ms.saturating_sub(self.started_at) >= MAX_RECORDING_MS => {
                    self.finish(cfg, &mut out);
                }
                _ => {}
            },
            Input::ProcessingDone { pasted } => {
                if self.state == State::Processing {
                    if cfg.sounds && pasted {
                        out.commands.push(Command::PlaySound(Sound::Paste));
                    }
                    self.state = State::Idle;
                    if let Some(queued) = self.queued.take() {
                        if cfg.permissions_ok {
                            match queued {
                                QueuedStart::Held { pressed_at } if self.ptt_held => {
                                    self.start(pressed_at, cfg, &mut out);
                                }
                                QueuedStart::Locked { pressed_at } => {
                                    self.start(pressed_at, cfg, &mut out);
                                    self.state = State::Locked;
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
        out
    }

    fn start(&mut self, now_ms: u64, cfg: &Config, out: &mut Outcome) {
        self.state = State::Recording;
        self.started_at = now_ms;
        if cfg.sounds {
            out.commands.push(Command::PlaySound(Sound::Start));
        }
        if cfg.mute_while_dictating {
            out.commands.push(Command::MuteOutput);
        }
        out.commands.push(Command::StartCapture);
    }

    fn finish(&mut self, cfg: &Config, out: &mut Outcome) {
        self.leave_capture(cfg, out);
        out.commands.push(Command::FinishCapture);
        if cfg.sounds {
            out.commands.push(Command::PlaySound(Sound::Stop));
        }
        self.state = State::Processing;
    }

    fn leave_capture(&self, cfg: &Config, out: &mut Outcome) {
        if cfg.mute_while_dictating {
            out.commands.push(Command::RestoreOutput);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CFG: Config = Config {
        permissions_ok: true,
        sounds: false,
        mute_while_dictating: false,
        activation: ShortcutActivation::PushToTalk,
    };

    fn recording_at(t: u64) -> Session {
        let mut s = Session::new();
        s.handle(Input::PttDown, t, &CFG);
        s
    }

    fn locked_at(t: u64) -> Session {
        let mut s = recording_at(t);
        s.handle(Input::Space, t + 100, &CFG);
        s.handle(Input::PttUp, t + 200, &CFG);
        s
    }

    #[test]
    fn fn_down_starts_recording() {
        let mut s = Session::new();
        let out = s.handle(Input::PttDown, 1_000, &CFG);
        assert_eq!(s.state(), State::Recording);
        assert_eq!(out.commands, vec![Command::StartCapture]);
    }

    #[test]
    fn release_threshold() {
        let mut s = recording_at(1_000);
        let out = s.handle(Input::PttUp, 1_300, &CFG);
        assert_eq!(s.state(), State::Processing);
        assert_eq!(out.commands, vec![Command::FinishCapture]);

        let mut s = recording_at(1_000);
        let out = s.handle(Input::PttUp, 1_299, &CFG);
        assert_eq!(s.state(), State::Idle);
        assert_eq!(out.commands, vec![Command::DiscardCapture]);
    }

    #[test]
    fn hold_or_toggle_and_toggle_modes() {
        let hot = Config { activation: ShortcutActivation::HoldOrToggle, ..CFG };
        let mut s = Session::new();
        s.handle(Input::PttDown, 1_000, &hot);
        let out = s.handle(Input::PttUp, 1_150, &hot);
        assert_eq!(s.state(), State::Locked, "short tap locks hands-free");
        assert!(out.commands.is_empty());
        let out = s.handle(Input::PttDown, 5_000, &hot);
        assert_eq!(s.state(), State::Processing);
        assert_eq!(out.commands, vec![Command::FinishCapture]);

        // holding >= MIN_HOLD_MS acts as normal push-to-talk
        let mut s = Session::new();
        s.handle(Input::PttDown, 1_000, &hot);
        let out = s.handle(Input::PttUp, 1_500, &hot);
        assert_eq!(s.state(), State::Processing);
        assert_eq!(out.commands, vec![Command::FinishCapture]);

        let toggle = Config { activation: ShortcutActivation::Toggle, ..CFG };
        let mut s = Session::new();
        s.handle(Input::PttDown, 1_000, &toggle);
        assert_eq!(s.state(), State::Locked);
        s.handle(Input::PttUp, 1_200, &toggle);
        assert_eq!(s.state(), State::Locked);
        s.handle(Input::PttDown, 2_000, &toggle);
        assert_eq!(s.state(), State::Processing);
    }

    #[test]
    fn space_locks() {
        let mut s = recording_at(0);
        let out = s.handle(Input::Space, 500, &CFG);
        assert_eq!(s.state(), State::Locked);
        assert!(out.consumed, "the space must not be typed into the focused app");
        assert!(out.commands.is_empty());

        let out = s.handle(Input::PttUp, 900, &CFG);
        assert_eq!(s.state(), State::Locked, "releasing fn keeps hands-free recording");
        assert!(out.commands.is_empty());
    }

    #[test]
    fn space_without_ptt_held_is_typed() {
        let mut s = Session::new();
        let out = s.handle(Input::Space, 0, &CFG);
        assert_eq!(s.state(), State::Idle);
        assert!(!out.consumed);

        let mut s = locked_at(0);
        let out = s.handle(Input::Space, 5_000, &CFG);
        assert_eq!(s.state(), State::Locked);
        assert!(!out.consumed);
    }

    #[test]
    fn fn_in_locked_finishes() {
        let mut s = locked_at(0);
        let out = s.handle(Input::PttDown, 10_000, &CFG);
        assert_eq!(s.state(), State::Processing);
        assert_eq!(out.commands, vec![Command::FinishCapture]);
        let out = s.handle(Input::PttUp, 10_100, &CFG);
        assert_eq!(s.state(), State::Processing);
        assert!(out.commands.is_empty());
    }

    #[test]
    fn esc_cancels() {
        let mut s = recording_at(0);
        let out = s.handle(Input::Esc, 800, &CFG);
        assert_eq!(s.state(), State::Cancelled);
        assert!(out.consumed);
        assert!(!out.commands.contains(&Command::FinishCapture));
        assert_eq!(out.commands, vec![Command::HoldCapture]);

        let mut s = locked_at(0);
        let out = s.handle(Input::Esc, 800, &CFG);
        assert_eq!(s.state(), State::Cancelled);
        assert!(!out.commands.contains(&Command::FinishCapture));

        let mut s = Session::new();
        let out = s.handle(Input::Esc, 0, &CFG);
        assert_eq!(s.state(), State::Idle);
        assert!(!out.consumed, "Esc in Idle belongs to the focused app");
        assert!(out.commands.is_empty());
    }

    #[test]
    fn cancel_button_acts_as_esc_and_confirm_as_fn() {
        let mut s = locked_at(0);
        s.handle(Input::Cancel, 800, &CFG);
        assert_eq!(s.state(), State::Cancelled);

        let mut s = locked_at(0);
        let out = s.handle(Input::Confirm, 800, &CFG);
        assert_eq!(s.state(), State::Processing);
        assert_eq!(out.commands, vec![Command::FinishCapture]);

        let mut s = recording_at(0);
        s.handle(Input::Confirm, 800, &CFG);
        assert_eq!(s.state(), State::Recording, "confirm only exists in hands-free");
    }

    #[test]
    fn undo_window() {
        let mut s = recording_at(0);
        s.handle(Input::Esc, 1_000, &CFG);
        let out = s.handle(Input::Undo, 6_000, &CFG);
        assert_eq!(s.state(), State::Processing);
        assert_eq!(out.commands, vec![Command::FinishCapture], "the held audio is transcribed");

        let mut s = recording_at(0);
        s.handle(Input::Esc, 1_000, &CFG);
        let out = s.handle(Input::Tick, 6_000, &CFG);
        assert_eq!(s.state(), State::Cancelled, "5000 ms is still inside the window");
        assert!(out.commands.is_empty());
        let out = s.handle(Input::Tick, 6_001, &CFG);
        assert_eq!(s.state(), State::Idle);
        assert_eq!(out.commands, vec![Command::DiscardCapture]);
        let out = s.handle(Input::Undo, 6_002, &CFG);
        assert_eq!(s.state(), State::Idle);
        assert!(out.commands.is_empty());

        let mut s = recording_at(0);
        s.handle(Input::Esc, 1_000, &CFG);
        let out = s.handle(Input::Undo, 6_001, &CFG);
        assert_eq!(s.state(), State::Cancelled);
        assert!(out.commands.is_empty());
    }

    #[test]
    fn no_permission_no_recording() {
        let cfg = Config { permissions_ok: false, ..CFG };
        let mut s = Session::new();
        let out = s.handle(Input::PttDown, 0, &cfg);
        assert_eq!(s.state(), State::Idle);
        assert!(out.commands.is_empty());
        let out = s.handle(Input::PttUp, 1_000, &cfg);
        assert_eq!(s.state(), State::Idle);
        assert!(out.commands.is_empty());
    }

    #[test]
    fn mute_while_dictating() {
        let on = Config { mute_while_dictating: true, ..CFG };

        let mut s = Session::new();
        let out = s.handle(Input::PttDown, 0, &on);
        assert_eq!(out.commands, vec![Command::MuteOutput, Command::StartCapture]);
        let out = s.handle(Input::PttUp, 1_000, &on);
        assert_eq!(out.commands, vec![Command::RestoreOutput, Command::FinishCapture]);

        let mut s = Session::new();
        s.handle(Input::PttDown, 0, &on);
        let out = s.handle(Input::Space, 100, &on);
        assert!(!out.commands.contains(&Command::RestoreOutput), "still dictating in Locked");
        s.handle(Input::PttUp, 200, &on);
        let out = s.handle(Input::Esc, 900, &on);
        assert_eq!(out.commands, vec![Command::RestoreOutput, Command::HoldCapture]);

        let mut s = Session::new();
        s.handle(Input::PttDown, 0, &on);
        let out = s.handle(Input::PttUp, 100, &on);
        assert_eq!(out.commands, vec![Command::RestoreOutput, Command::DiscardCapture]);

        let mut s = Session::new();
        let mut all = s.handle(Input::PttDown, 0, &CFG).commands;
        all.extend(s.handle(Input::PttUp, 1_000, &CFG).commands);
        assert!(!all.contains(&Command::MuteOutput));
        assert!(!all.contains(&Command::RestoreOutput));
    }

    #[test]
    fn sounds_follow_setting() {
        let on = Config { sounds: true, ..CFG };
        let mut s = Session::new();
        let start = s.handle(Input::PttDown, 0, &on);
        assert_eq!(start.commands, vec![Command::PlaySound(Sound::Start), Command::StartCapture]);
        let stop = s.handle(Input::PttUp, 1_000, &on);
        assert_eq!(stop.commands, vec![Command::FinishCapture, Command::PlaySound(Sound::Stop)]);
        let done = s.handle(Input::ProcessingDone { pasted: true }, 2_000, &on);
        assert_eq!(done.commands, vec![Command::PlaySound(Sound::Paste)]);
        assert_eq!(s.state(), State::Idle);

        let mut s = Session::new();
        s.handle(Input::PttDown, 0, &on);
        s.handle(Input::PttUp, 1_000, &on);
        let done = s.handle(Input::ProcessingDone { pasted: false }, 2_000, &on);
        assert!(done.commands.is_empty());

        let mut s = Session::new();
        let mut all = s.handle(Input::PttDown, 0, &CFG).commands;
        all.extend(s.handle(Input::PttUp, 1_000, &CFG).commands);
        all.extend(s.handle(Input::ProcessingDone { pasted: true }, 2_000, &CFG).commands);
        assert!(all.iter().all(|c| !matches!(c, Command::PlaySound(_))));
    }

    #[test]
    fn keys_are_ignored_while_processing_if_released_in_ptt_and_queued_when_held_or_tapped() {
        let mut s = recording_at(0);
        s.handle(Input::PttUp, 1_000, &CFG);
        let out = s.handle(Input::PttDown, 1_100, &CFG);
        assert_eq!(s.state(), State::Processing);
        assert!(out.commands.is_empty());
        s.handle(Input::PttUp, 1_200, &CFG);
        s.handle(Input::ProcessingDone { pasted: true }, 1_500, &CFG);
        assert_eq!(s.state(), State::Idle);
        s.handle(Input::PttDown, 1_600, &CFG);
        assert_eq!(s.state(), State::Recording, "the next dictation starts normally");

        // Held across ProcessingDone -> starts Recording automatically
        let mut s = recording_at(0);
        s.handle(Input::PttUp, 1_000, &CFG);
        s.handle(Input::PttDown, 1_100, &CFG);
        let out = s.handle(Input::ProcessingDone { pasted: true }, 1_500, &CFG);
        assert_eq!(s.state(), State::Recording);
        assert_eq!(out.commands, vec![Command::StartCapture]);

        // Tapped during Processing in HoldOrToggle -> starts Locked automatically
        let hot = Config { activation: ShortcutActivation::HoldOrToggle, ..CFG };
        let mut s = Session::new();
        s.handle(Input::PttDown, 0, &hot);
        s.handle(Input::PttUp, 1_000, &hot);
        s.handle(Input::PttDown, 1_100, &hot);
        s.handle(Input::PttUp, 1_200, &hot);
        let out = s.handle(Input::ProcessingDone { pasted: true }, 1_500, &hot);
        assert_eq!(s.state(), State::Locked);
        assert_eq!(out.commands, vec![Command::StartCapture]);
    }

    #[test]
    fn stuck_key_stops_at_sixty_minutes() {
        let mut s = locked_at(0);
        s.handle(Input::Tick, MAX_RECORDING_MS - 1, &CFG);
        assert_eq!(s.state(), State::Locked);
        let out = s.handle(Input::Tick, MAX_RECORDING_MS, &CFG);
        assert_eq!(s.state(), State::Processing);
        assert_eq!(out.commands, vec![Command::FinishCapture]);
    }
}
