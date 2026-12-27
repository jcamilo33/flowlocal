//! Runs the real model on synthesized Portuguese speech. Needs the model file
//! (see `default_model_path`); there is no mock of the engine.

use flowlocal_engine::{default_model_path, join_pieces, quiet_cut, Engine, PIECE_MAX, PIECE_MIN, SAMPLE_RATE};
use std::time::Instant;

#[test]
fn a_long_dictation_in_pieces_keeps_every_word_and_ends_sooner() {
    let engine = Engine::load(&default_model_path()).expect("model");
    // 38.6 s of Portuguese, five different sentences (macOS `say`, voice Luciana)
    let long = clip("pt-long.wav");
    engine.transcribe(&long[..SAMPLE_RATE as usize * 2], &["pt"], "").expect("warm-up");

    let started = Instant::now();
    let whole = engine.transcribe(&long, &["pt", "en"], "").expect("whole").text;
    let whole_ms = started.elapsed().as_millis();

    // what the app does: one piece while the key is held, the rest after
    let cut = quiet_cut(&long, PIECE_MIN, PIECE_MAX);
    let at = cut as f32 / SAMPLE_RATE as f32;
    let around = &long[cut - 800..cut + 800];
    let rms = (around.iter().map(|s| s * s).sum::<f32>() / around.len() as f32).sqrt();
    assert!(rms < 0.01, "the cut at {at:.2} s is not in a pause (rms {rms})");
    let first = engine.transcribe_rest(&long[..cut], &["pt", "en"], "").expect("piece");
    assert_eq!(first.language.as_deref(), Some("pt"));
    let started = Instant::now();
    let rest = engine.transcribe_rest(&long[cut..], &["pt"], "").expect("rest");
    let rest_ms = started.elapsed().as_millis();
    let joined = join_pieces(&[first.text, rest.text]);

    for word in ["orçamento", "contratos", "planilha", "contador", "aplicativo", "relatórios", "florianópolis"] {
        assert!(joined.to_lowercase().contains(word), "{word:?} missing in pieces: {joined}");
        assert!(whole.to_lowercase().contains(word), "{word:?} missing at once: {whole}");
    }
    assert!(rest_ms < whole_ms, "the end took {rest_ms} ms, the whole {whole_ms} ms");
    eprintln!("38.6 s dictation: wait {rest_ms} ms in pieces vs {whole_ms} ms at once (cut at {at:.1} s)");
}

#[test]
fn a_short_end_after_a_piece_still_gets_its_word() {
    let engine = Engine::load(&default_model_path()).expect("model");
    // "Hoje" alone, 0.45 s: a whole dictation this short is a tap, an end is not
    let end = &fixture()[..SAMPLE_RATE as usize * 45 / 100];
    assert_eq!(engine.transcribe(end, &["pt"], "").unwrap().text, "");
    assert!(engine.transcribe_rest(end, &["pt"], "").unwrap().text.to_lowercase().contains("hoje"));
}

fn fixture() -> Vec<f32> {
    clip("pt-10s.wav")
}

fn clip(name: &str) -> Vec<f32> {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    let mut reader = hound::WavReader::open(path).expect("fixture wav");
    let spec = reader.spec();
    assert_eq!((spec.sample_rate, spec.channels), (SAMPLE_RATE, 1));
    reader.samples::<i16>().map(|s| s.unwrap() as f32 / 32_768.0).collect()
}

#[test]
fn transcribes_portuguese_clip() {
    let samples = fixture();
    let seconds = samples.len() as f32 / SAMPLE_RATE as f32;
    assert!((10.0..11.0).contains(&seconds), "the clip is {seconds} s");

    let engine = Engine::load(&default_model_path()).expect("model");
    // "with the model loaded": the first run also compiles the GPU kernels
    engine.transcribe(&samples[..SAMPLE_RATE as usize * 2], &["pt"], "").expect("warm-up");

    let started = Instant::now();
    let out = engine.transcribe(&samples, &["pt"], "").expect("transcription");
    let elapsed = started.elapsed();

    let text = out.text.to_lowercase();
    for word in ["relatório", "financeiro", "clínica", "proposta", "cliente", "reunião", "amanhã"] {
        assert!(text.contains(word), "missing {word:?} in {text:?}");
    }
    assert_eq!(out.language.as_deref(), Some("pt"));
    assert!(elapsed.as_secs_f32() < 5.0, "took {elapsed:?} for a {seconds} s clip");
    eprintln!("transcribed {seconds:.1} s in {elapsed:?}: {}", out.text);
}

#[test]
fn the_prompt_reaches_the_model() {
    let engine = Engine::load(&default_model_path()).expect("model");
    let samples = fixture();
    let plain = engine.transcribe(&samples, &["pt"], "").expect("transcription").text;
    // Whisper continues in the style of its prompt: one with no capitals and
    // no punctuation shows in the output only if the model received it.
    let prompt = "hoje eu preciso revisar tudo em minusculas sem pontuacao nenhuma e sem acentos por favor";
    let styled = engine.transcribe(&samples, &["pt"], prompt).expect("transcription").text;
    assert!(plain.starts_with("Hoje") && plain.ends_with('.'), "{plain:?}");
    assert!(styled.starts_with("hoje") && !styled.ends_with('.'), "the prompt did not shape {styled:?}");
    assert!(styled.contains("relatório financeiro"), "{styled:?}");
}

#[test]
fn silence_returns_no_text_without_running_the_model() {
    let engine = Engine::load(&default_model_path()).expect("model");
    let started = Instant::now();
    let out = engine.transcribe(&vec![0.0; SAMPLE_RATE as usize * 5], &["pt"], "").unwrap();
    assert_eq!(out.text, "");
    assert!(started.elapsed().as_millis() < 50);
}

#[test]
fn detects_the_language_when_none_is_given() {
    let engine = Engine::load(&default_model_path()).expect("model");
    let out = engine.transcribe(&fixture(), &[], "").expect("transcription");
    assert_eq!(out.language.as_deref(), Some("pt"));
    assert!(out.text.to_lowercase().contains("relatório"));
    let en = engine.transcribe(&clip("en-6s.wav"), &[], "").expect("transcription");
    assert_eq!(en.language.as_deref(), Some("en"), "{:?}", en.text);
}

#[test]
fn a_missing_model_is_an_error_not_a_panic() {
    let err = Engine::load(std::path::Path::new("/nonexistent/model.bin")).err().expect("error");
    assert!(err.contains("model not found"), "{err}");
}

#[test]
fn portuguese_or_english_is_chosen_per_dictation() {
    let engine = Engine::load(&default_model_path()).expect("model");
    let pt_en = ["pt", "en"];

    let pt = engine.transcribe(&fixture(), &pt_en, "").expect("transcription");
    assert_eq!(pt.language.as_deref(), Some("pt"), "{:?}", pt.text);
    assert!(pt.text.to_lowercase().contains("relatório"), "{:?}", pt.text);

    let en = engine.transcribe(&clip("en-6s.wav"), &pt_en, "").expect("transcription");
    assert_eq!(en.language.as_deref(), Some("en"), "{:?}", en.text);
    let text = en.text.to_lowercase();
    assert!(text.contains("pull request") && text.contains("database migration"), "{text:?}");
}

#[test]
fn a_tap_too_short_for_a_word_returns_no_text_without_running_the_model() {
    let engine = Engine::load(&default_model_path()).expect("model");
    // the start of real speech, loud enough to pass the silence gate
    let tap = &fixture()[..SAMPLE_RATE as usize * 4 / 10];
    let started = Instant::now();
    let out = engine.transcribe(tap, &["pt", "en"], "").unwrap();
    assert_eq!(out.text, "");
    assert!(started.elapsed().as_millis() < 50);
}

#[test]
fn leading_silence_before_portuguese_still_detects_portuguese() {
    let engine = Engine::load(&default_model_path()).expect("model");
    let mut padded = vec![0.0f32; SAMPLE_RATE as usize * 10];
    padded.extend_from_slice(&fixture());
    let out = engine.transcribe(&padded, &["pt", "en"], "").expect("transcription");
    assert_eq!(out.language.as_deref(), Some("pt"), "{:?}", out.text);
    assert!(out.text.to_lowercase().contains("relatório"), "{:?}", out.text);
}

#[test]
fn steady_background_hum_without_speech_returns_empty() {
    let engine = Engine::load(&default_model_path()).expect("model");
    let hum: Vec<f32> = (0..SAMPLE_RATE as usize * 15).map(|i| ((i as f32 * 0.37).sin()) * 0.003).collect();
    let started = Instant::now();
    let out = engine.transcribe(&hum, &["pt", "en"], "").unwrap();
    assert_eq!(out.text, "");
    assert!(started.elapsed().as_millis() < 200);
}
