//! Voice activity detection (Earshot) with pre-roll and hangover smoothing.
//! Strips silence and background noise before language detection and Whisper.

use std::collections::VecDeque;

/// 16 ms at 16 kHz: the frame size expected by Earshot.
pub const FRAME_SAMPLES: usize = 256;
const DEFAULT_THRESHOLD: f32 = 0.45;
/// ~450 ms before speech onset so initial consonants are never clipped.
const PREFILL_FRAMES: usize = 28;
/// ~450 ms after speech ends so trailing syllables and short pauses survive.
const HANGOVER_FRAMES: usize = 28;
/// ~48 ms of consecutive voice before opening the gate (filters clicks/taps).
const ONSET_FRAMES: usize = 3;

struct BufferedFrame {
    samples: [f32; FRAME_SAMPLES],
    emitted: bool,
}

/// Filters 16 kHz mono audio, returning only frames containing speech (plus
/// prefill and hangover). Pure silence or steady non-speech noise returns empty.
pub fn filter_speech(samples: &[f32]) -> Vec<f32> {
    if samples.len() < FRAME_SAMPLES {
        return Vec::new();
    }
    let mut detector = earshot::Detector::default_boxed();
    let mut buffer: VecDeque<BufferedFrame> = VecDeque::with_capacity(PREFILL_FRAMES + 2);
    let mut out = Vec::with_capacity(samples.len());
    let mut in_speech = false;
    let mut onset_counter = 0usize;
    let mut hangover_counter = 0usize;

    let mut chunks = samples.chunks_exact(FRAME_SAMPLES);
    for chunk in &mut chunks {
        let mut frame = [0.0f32; FRAME_SAMPLES];
        frame.copy_from_slice(chunk);
        let mut clamped = frame;
        for s in &mut clamped {
            *s = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
        }
        let voiced = detector.predict_f32(&clamped) >= DEFAULT_THRESHOLD;

        buffer.push_back(BufferedFrame { samples: frame, emitted: false });
        while buffer.len() > PREFILL_FRAMES + 1 {
            buffer.pop_front();
        }

        if voiced {
            onset_counter += 1;
            hangover_counter = HANGOVER_FRAMES;
            if !in_speech && onset_counter >= ONSET_FRAMES {
                in_speech = true;
                for bf in &mut buffer {
                    if !bf.emitted {
                        out.extend_from_slice(&bf.samples);
                        bf.emitted = true;
                    }
                }
            } else if in_speech {
                if let Some(last) = buffer.back_mut() {
                    if !last.emitted {
                        out.extend_from_slice(&last.samples);
                        last.emitted = true;
                    }
                }
            }
        } else {
            onset_counter = 0;
            if in_speech {
                if hangover_counter > 0 {
                    hangover_counter -= 1;
                    if let Some(last) = buffer.back_mut() {
                        if !last.emitted {
                            out.extend_from_slice(&last.samples);
                            last.emitted = true;
                        }
                    }
                } else {
                    in_speech = false;
                }
            }
        }
    }

    let rem = chunks.remainder();
    if in_speech && !rem.is_empty() {
        out.extend_from_slice(rem);
    }
    out
}

/// Up to `max_samples` of detected speech, used for language identification so
/// leading silence never decides the language.
pub fn speech_head(samples: &[f32], max_samples: usize) -> Vec<f32> {
    let mut speech = filter_speech(samples);
    if speech.len() > max_samples {
        speech.truncate(max_samples);
    }
    speech
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_and_hum_produce_no_speech() {
        assert!(filter_speech(&vec![0.0; 16_000 * 5]).is_empty());
        let hum: Vec<f32> = (0..16_000 * 10).map(|i| ((i as f32 * 0.37).sin()) * 0.003).collect();
        assert!(filter_speech(&hum).is_empty());
    }
}
