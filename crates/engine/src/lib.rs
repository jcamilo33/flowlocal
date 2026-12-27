//! Local speech-to-text: whisper.cpp through `whisper-rs`, using Metal GPU on
//! Apple silicon and CPU on Intel Macs. The model stays in memory between dictations.

pub mod vad;

use std::path::{Path, PathBuf};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

pub const SAMPLE_RATE: u32 = 16_000;

/// whisper.cpp rejects very short input; shorter audio is padded with silence.
const MIN_SAMPLES: usize = (SAMPLE_RATE as usize * 11) / 10;
/// Below this RMS the buffer is silence and the model is not run at all.
const SILENCE_RMS: f32 = 0.0015;
/// A tap shorter than this holds no word; whisper only invents one for it
/// ("E aí", "Obrigado."), so the model is not run at all.
const MIN_SPEECH_SAMPLES: usize = SAMPLE_RATE as usize / 2;
const THREADS: usize = 4;

/// While the key is held, the recording is transcribed in pieces of 20 to 28 s
/// (whisper reads 30 s at a time), so releasing it leaves only the last piece.
pub const PIECE_MIN: usize = SAMPLE_RATE as usize * 20;
pub const PIECE_MAX: usize = SAMPLE_RATE as usize * 28;

/// Where to end a piece: the middle of the quietest 200 ms between `min` and
/// `max`, the pause least likely to split a word.
pub fn quiet_cut(samples: &[f32], min: usize, max: usize) -> usize {
    const WINDOW: usize = SAMPLE_RATE as usize / 5;
    const STEP: usize = SAMPLE_RATE as usize / 50;
    let end = max.min(samples.len());
    let mut best = (f32::MAX, end);
    let mut at = min;
    while at + WINDOW <= end {
        let energy: f32 = samples[at..at + WINDOW].iter().map(|s| s * s).sum();
        if energy < best.0 {
            best = (energy, at + WINDOW / 2);
        }
        at += STEP;
    }
    best.1
}

/// Pieces transcribed one after another, as one text.
pub fn join_pieces<S: AsRef<str>>(pieces: &[S]) -> String {
    pieces.iter().map(|p| p.as_ref().trim()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuts_in_the_quietest_pause() {
        let sr = SAMPLE_RATE as usize;
        // speech everywhere except a 300 ms pause at 23.5 s and a shorter, louder dip at 21 s
        let mut s: Vec<f32> = (0..sr * 30).map(|i| (i as f32 * 0.05).sin() * 0.3).collect();
        s[sr * 21..sr * 21 + sr / 10].iter_mut().for_each(|x| *x *= 0.2);
        s[sr * 47 / 2..sr * 47 / 2 + sr * 3 / 10].iter_mut().for_each(|x| *x = 0.0);
        let cut = quiet_cut(&s, PIECE_MIN, PIECE_MAX);
        assert!((sr * 47 / 2..sr * 47 / 2 + sr * 3 / 10).contains(&cut), "cut at {} s", cut as f32 / sr as f32);
        // shorter than the range: no window fits, the cut is the end
        assert_eq!(quiet_cut(&s[..sr * 10], PIECE_MIN, PIECE_MAX), sr * 10);
    }

    #[test]
    fn pieces_join_with_one_space() {
        assert_eq!(join_pieces(&[" Primeira parte. ", "", "segunda parte."]), "Primeira parte. segunda parte.");
        assert_eq!(join_pieces::<&str>(&[]), "");
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Output {
    pub text: String,
    /// Language whisper used or detected, as a two-letter code.
    pub language: Option<String>,
}

pub struct Engine {
    ctx: WhisperContext,
}

/// Where the model lives on this machine.
pub fn default_model_path() -> PathBuf {
    if let Ok(path) = std::env::var("FLOWLOCAL_MODEL") {
        return PathBuf::from(path);
    }
    let home = std::env::var("HOME").unwrap_or_default();
    PathBuf::from(home).join("Library/Application Support/FlowLocal/ggml-large-v3-turbo.bin")
}

impl Engine {
    pub fn load(model: &Path) -> Result<Engine, String> {
        if !model.exists() {
            return Err(format!("model not found: {}", model.display()));
        }
        let mut params = WhisperContextParameters::default();
        let use_metal = cfg!(all(target_os = "macos", target_arch = "aarch64"));
        params.use_gpu(use_metal);
        params.flash_attn(use_metal);
        let ctx = WhisperContext::new_with_params(model, params)
            .map_err(|e| format!("failed to load model: {e}"))?;
        Ok(Engine { ctx })
    }

    /// Transcribes 16 kHz mono samples. `languages` holds codes such as `pt`:
    /// one is used as is, several are detected among, none detects any.
    /// `prompt` biases spelling toward the user's words.
    pub fn transcribe(&self, samples: &[f32], languages: &[&str], prompt: &str) -> Result<Output, String> {
        if samples.len() < MIN_SPEECH_SAMPLES {
            return Ok(Output::default());
        }
        self.transcribe_rest(samples, languages, prompt)
    }

    /// Like `transcribe`, for the end of a dictation whose earlier pieces were
    /// already transcribed: a short end can still hold a word ("sim").
    pub fn transcribe_rest(&self, samples: &[f32], languages: &[&str], prompt: &str) -> Result<Output, String> {
        if samples.is_empty() || rms(samples) < SILENCE_RMS {
            return Ok(Output::default());
        }
        let speech = vad::filter_speech(samples);
        if speech.is_empty() || rms(&speech) < SILENCE_RMS {
            return Ok(Output::default());
        }
        let mut padded;
        let samples = if speech.len() < MIN_SAMPLES {
            padded = speech;
            padded.resize(MIN_SAMPLES, 0.0);
            &padded[..]
        } else {
            &speech[..]
        };

        let mut state = self.ctx.create_state().map_err(|e| format!("state: {e}"))?;
        let language = match languages {
            [one] => *one,
            any_or_several => detect_among(&mut state, samples, any_or_several)?,
        };
        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_language(Some(language));
        if !prompt.is_empty() {
            params.set_initial_prompt(prompt);
        }
        params.set_n_threads(THREADS as i32);
        params.set_translate(false);
        params.set_no_context(true);
        params.set_no_timestamps(true);
        params.set_suppress_blank(true);
        params.set_suppress_nst(true);
        params.set_temperature(0.0);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_special(false);
        params.set_print_timestamps(false);
        state.full(params, samples).map_err(|e| format!("transcription failed: {e}"))?;

        let mut text = String::new();
        for segment in state.as_iter() {
            let piece = segment.to_str_lossy().map_err(|e| format!("segment: {e}"))?;
            text.push_str(&piece);
        }
        Ok(Output { text: text.trim().to_string(), language: Some(language.to_string()) })
    }
}

/// Encoder positions the language is judged on: 500 of whisper's 1500, the
/// first 10 s. On 40 real Portuguese dictations 5 s chose English for 11 of
/// them; 10 s agreed with the whole 30 s window on all 40, at a third of its cost.
const DETECT_AUDIO_CTX: usize = 500;

/// The most likely of `codes`, or of every language when `codes` is empty.
/// Whisper's own "auto" encodes a full 30 s window again for this and can turn
/// Portuguese into Galician; this encodes 10 s and lets only `codes` win.
fn detect_among(state: &mut WhisperState, samples: &[f32], codes: &[&str]) -> Result<&'static str, String> {
    // whisper.cpp takes the encoder size only from `full`, and the state keeps
    // it: a one-token pass over the window sets it for `lang_detect`.
    let window = &samples[..samples.len().min(DETECT_AUDIO_CTX * 2 * 160)];
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some(codes.first().copied().unwrap_or("en")));
    params.set_audio_ctx(DETECT_AUDIO_CTX as i32);
    params.set_max_tokens(1);
    params.set_single_segment(true);
    params.set_no_timestamps(true);
    params.set_n_threads(THREADS as i32);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    state.full(params, window).map_err(|e| format!("language window: {e}"))?;
    let (_, probs) = state.lang_detect(0, THREADS).map_err(|e| format!("language: {e}"))?;
    let ids: Vec<i32> = if codes.is_empty() {
        (0..probs.len() as i32).collect()
    } else {
        codes.iter().filter_map(|c| whisper_rs::get_lang_id(c)).collect()
    };
    let best = ids.into_iter().max_by(|a, b| probs[*a as usize].total_cmp(&probs[*b as usize])).ok_or("no language")?;
    whisper_rs::get_lang_str(best).ok_or_else(|| format!("language id {best}"))
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// Keeps whisper.cpp from writing its progress log to stderr.
pub fn silence_logs() {
    whisper_rs::install_logging_hooks();
}
