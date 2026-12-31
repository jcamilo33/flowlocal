"use strict";
(() => {
  const tauri = window.__TAURI__;
  const invoke = (cmd, args) => tauri.core.invoke(cmd, args);
  const $ = (id) => document.getElementById(id);

  function h(tag, props = {}, children = []) {
    const el = document.createElement(tag);
    for (const [k, v] of Object.entries(props)) {
      if (k === "class") el.className = v;
      else if (k === "text") el.textContent = v;
      else if (k.startsWith("data-") || k.startsWith("aria-") || k === "role") el.setAttribute(k, v);
      else el[k] = v;
    }
    for (const c of children) {
      if (c != null) el.append(typeof c === "string" ? document.createTextNode(c) : c);
    }
    return el;
  }

  const PTT_LABELS = { fn: "fn", right_option: "Right Option", right_command: "Right Command" };

  const I18N = {
    en: {
      langName: "English",
      welcomeWords: ["Meet", "FlowLocal"],
      welcomeSub: "Fast, private voice dictation on your Mac—100% offline with Whisper.",
      welcomeCta: "Let's do it!",
      pressEnter: "Press Enter ↵",
      soundOn: "♪ Sound Chime: On",
      soundOff: "♪ Sound Chime: Off",
      skip: "Skip",
      continue: "Continue",
      finish: "Finish",
      closeHint: "Close onboarding",
      demoOverline: "Interactive Demo",
      stepIndicator: (i, n) => `Step ${i} of ${n}`,
      steps: [
        {
          short: "Dictation",
          title: "Hold, Speak & Paste",
          subtitle: "Hold your hotkey in any app to start dictating. FlowLocal captures your voice locally and pastes cleanly at your cursor—restoring your clipboard afterwards.",
          tip: "FlowLocal uses receipt-sequenced pasteboard restore so your copied items are never lost.",
          challenges: [
            { id: "hold_key", label: "Hold your hotkey (or click Simulate) to start Flow Bar.", keys: ["fn"] },
            { id: "transcribe", label: "Watch local Whisper waveform & transcription.", keys: ["●"] },
            { id: "paste", label: "Text pastes into Notes without stealing focus.", keys: ["⌘", "V"] },
          ],
          prompts: {
            ready: "Click 'Simulate Dictation' on the right (or here) to start recording.",
            recording: "Listening locally... Transcribing with local Whisper...",
            processing: "Transcribing offline with Whisper...",
            done: "Pasted into Notes! Click here or Replay to run the dictation flow again.",
          },
        },
        {
          short: "Modes",
          title: "Activation & Languages",
          subtitle: "Choose how your shortcut triggers dictation and pick the Whisper languages you speak. Your selection saves directly to FlowLocal settings.",
          tip: "You can switch between Push-to-Talk, Hold-or-Tap, and Tap-to-Toggle anytime in General Settings.",
          challenges: [
            { id: "pick_mode", label: "Choose Push-to-Talk, Hold-or-Tap, or Tap-to-Toggle.", keys: ["fn"] },
            { id: "pick_lang", label: "Select your spoken languages (PT / EN / ES / Auto).", keys: ["PT", "EN"] },
          ],
          prompts: {
            ready: "Pick an activation mode and language pill on the stage to save your workflow.",
            done: "Shortcut mode & languages saved! Ready for custom vocabulary.",
          },
        },
        {
          short: "Dictionary",
          title: "Dictionary & Snippets",
          subtitle: "Teach FlowLocal exact spellings for names and technical terms, or expand short spoken phrases into full templates.",
          tip: "Audio is saved locally (last 100 recordings) and can be revealed in Finder with one click.",
          challenges: [
            { id: "test_dict", label: "Apply smart dictionary fix on a transcript.", keys: ["Aa"] },
            { id: "test_snippet", label: "Expand a spoken trigger into a snippet.", keys: ["✂"] },
            { id: "test_finder", label: "Reveal recorded .wav in Finder.", keys: ["⌘", "R"] },
          ],
          prompts: {
            ready: "Click 'Run Smart Rewrite' on the stage to see Dictionary + Snippet expansion live.",
            done: "Smart rewrite & Finder reveal verified! Next: OS Permissions.",
          },
        },
        {
          short: "Permissions",
          title: "Permissions & Privacy",
          subtitle: "FlowLocal runs entirely on your Mac. These macOS grants enable microphone capture, global hotkeys, and automatic Cmd+V paste.",
          tip: "If macOS quarantined a manual download, reinstall via install.sh before granting Accessibility.",
          challenges: [
            { id: "grant_mic", label: "Allow Microphone access (Required).", keys: ["🎙"] },
            { id: "grant_ax", label: "Allow Accessibility for global hotkey & paste.", keys: ["♿"] },
          ],
          prompts: {
            ready: "Grant Microphone and Accessibility on the right—FlowLocal detects changes automatically.",
            done: "All required macOS permissions granted! You are ready to launch FlowLocal.",
          },
        },
      ],
      privacyOverline: "No matter what you choose",
      pp: [
        ["100% On-Device & Private", "Whisper transcription runs locally on your Mac. Zero audio leaves your device."],
        ["You trigger every dictation", "FlowLocal stays idle until you press your shortcut."],
        ["Undo anytime in Settings", "Revoke grants in System Settings whenever you like."],
      ],
      compOverline: "SETUP COMPLETE",
      compTitle: "You're All Set!",
      compSub: "FlowLocal is ready in your menu bar. Hold your hotkey to dictate in any app—100% locally.",
      compCta: "Start Using FlowLocal",
      compEsc: "Press Esc to review previous steps",
      bento: [
        ["Push-to-Talk Dictation", "Hold your hotkey anywhere, speak naturally, and release to paste at cursor."],
        ["Hold or Tap Modes", "Switch between push-to-talk, tap-to-toggle, or auto-detect languages."],
        ["Dictionary & Snippets", "Auto-correct names with smart matching and expand voice shortcuts."],
        ["Menu Bar Hub", "Browse history, play local recordings, and open audio in Finder."],
      ],
      pills: ["⚙ Open Hub & Settings", "↺ Review Steps"],
    },
    pt: {
      langName: "Português",
      welcomeWords: ["Conheça o", "FlowLocal"],
      welcomeSub: "Ditado por voz rápido e privado no seu Mac—100% offline com Whisper.",
      welcomeCta: "Vamos começar!",
      pressEnter: "Pressione Enter ↵",
      soundOn: "♪ Som de Entrada: Ligado",
      soundOff: "♪ Som de Entrada: Desligado",
      skip: "Pular",
      continue: "Continuar",
      finish: "Concluir",
      closeHint: "Fechar tutorial",
      demoOverline: "Demo Interativa",
      stepIndicator: (i, n) => `Passo ${i} de ${n}`,
      steps: [
        {
          short: "Ditado",
          title: "Segure, Fale e Cole",
          subtitle: "Segure o atalho em qualquer app para ditar. O FlowLocal transcreve localmente e cola no cursor—restaurando sua área de transferência em seguida.",
          tip: "O FlowLocal restaura o clipboard por recibo de leitura para nunca perder o que você copiou.",
          challenges: [
            { id: "hold_key", label: "Segure o atalho (ou clique Simular) para abrir o Flow Bar.", keys: ["fn"] },
            { id: "transcribe", label: "Observe a onda sonora e transcrição Whisper.", keys: ["●"] },
            { id: "paste", label: "Texto colado no Notas sem roubar o foco.", keys: ["⌘", "V"] },
          ],
          prompts: {
            ready: "Clique em 'Simular Ditado' ao lado (ou aqui) para iniciar a gravação.",
            recording: "Ouvindo localmente... Preparando transcrição Whisper.",
            processing: "Transcrevendo offline com Whisper...",
            done: "Colado no Notas! Clique aqui ou em Replay para testar novamente.",
          },
        },
        {
          short: "Modos",
          title: "Ativação e Idiomas",
          subtitle: "Escolha como o atalho inicia o ditado e defina os idiomas do Whisper. Sua escolha já fica salva nas configurações do FlowLocal.",
          tip: "Você pode alternar entre Push-to-Talk, Segurar/Tocar ou Toggle em Configurações > Geral.",
          challenges: [
            { id: "pick_mode", label: "Escolha Push-to-Talk, Segurar/Tocar ou Toggle.", keys: ["fn"] },
            { id: "pick_lang", label: "Selecione seus idiomas (PT / EN / ES / Auto).", keys: ["PT", "EN"] },
          ],
          prompts: {
            ready: "Escolha um modo de ativação e os idiomas no palco à direita.",
            done: "Modo e idiomas salvos! Vamos para o vocabulário.",
          },
        },
        {
          short: "Dicionário",
          title: "Dicionário e Snippets",
          subtitle: "Ensine grafias exatas ao FlowLocal ou expanda frases faladas em textos completos automaticamente.",
          tip: "Os últimos 100 áudios ficam salvos localmente e podem ser abertos no Finder em 1 clique.",
          challenges: [
            { id: "test_dict", label: "Aplicar correção inteligente do dicionário.", keys: ["Aa"] },
            { id: "test_snippet", label: "Expandir gatilho falado em snippet.", keys: ["✂"] },
            { id: "test_finder", label: "Revelar áudio .wav no Finder.", keys: ["⌘", "R"] },
          ],
          prompts: {
            ready: "Clique em 'Executar Correção' no palco para ver Dicionário + Snippet ao vivo.",
            done: "Correção e Finder verificados! Próximo: Permissões do macOS.",
          },
        },
        {
          short: "Permissões",
          title: "Permissões e Privacidade",
          subtitle: "O FlowLocal roda 100% no seu Mac. Estas permissões do macOS liberam o microfone, o atalho global e a colagem automática Cmd+V.",
          tip: "Se o macOS colocou o app em quarentena, reinstale via install.sh antes de liberar Acessibilidade.",
          challenges: [
            { id: "grant_mic", label: "Permitir acesso ao Microfone (Obrigatório).", keys: ["🎙"] },
            { id: "grant_ax", label: "Permitir Acessibilidade para atalho global e cola.", keys: ["♿"] },
          ],
          prompts: {
            ready: "Conceda Microfone e Acessibilidade ao lado—o FlowLocal detecta automaticamente.",
            done: "Todas as permissões liberadas! Pronto para usar o FlowLocal.",
          },
        },
      ],
      privacyOverline: "Independente da sua escolha",
      pp: [
        ["100% No Dispositivo e Privado", "O Whisper roda localmente no seu Mac. Nenhum áudio sai da máquina."],
        ["Você dispara cada ditado", "O FlowLocal fica ocioso até você pressionar seu atalho."],
        ["Revogue quando quiser", "Altere ou remova permissões nos Ajustes do Sistema a qualquer momento."],
      ],
      compOverline: "CONFIGURAÇÃO CONCLUÍDA",
      compTitle: "Tudo Pronto!",
      compSub: "O FlowLocal está pronto na barra de menus. Segure o atalho para ditar em qualquer app—100% local.",
      compCta: "Começar a Usar o FlowLocal",
      compEsc: "Pressione Esc para revisar os passos anteriores",
      bento: [
        ["Ditado Push-to-Talk", "Segure o atalho em qualquer app, fale naturalmente e solte para colar no cursor."],
        ["Modos Segurar ou Tocar", "Alterne entre push-to-talk, tap-to-toggle e seleção de idiomas offline."],
        ["Dicionário e Snippets", "Corrija nomes automaticamente e expanda comandos de voz em templates."],
        ["Menu Bar Hub", "Acesse histórico, ouça gravações locais e abra a pasta de áudios no Finder."],
      ],
      pills: ["⚙ Abrir Hub e Ajustes", "↺ Rever Passos"],
    },
  };

  const browserLang = (navigator.language || "").toLowerCase();
  const state = {
    lang: browserLang.startsWith("pt") ? "pt" : "en",
    phase: "welcome", // welcome | steps | completion
    step: 0,
    soundOn: true,
    pttKey: "fn",
    completedChallenges: new Set(),
    step1Stage: "ready",
    typedText: "",
    activationMode: "push_to_talk",
    languages: new Set(["pt", "en"]),
    secureInputPreview: false,
    dictApplied: false,
    finderRevealed: false,
    micStatus: "not_asked",
    axStatus: false,
    quarantined: false,
    showOsGuide: false,
  };

  let auroraRAF = null;
  let waveTimer = null;
  let permPollTimer = null;

  function stopPermPolling() {
    if (permPollTimer) {
      clearInterval(permPollTimer);
      permPollTimer = null;
    }
  }

  function startPermPolling() {
    stopPermPolling();
    refreshPermissions();
    permPollTimer = setInterval(refreshPermissions, 1200);
  }

  function drawGrain() {
    const canvas = $("grain-canvas");
    if (!canvas || !canvas.getContext) return;
    try {
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      const w = canvas.width = 160;
      const h = canvas.height = 160;
      const img = ctx.createImageData(w, h);
      for (let i = 0; i < img.data.length; i += 4) {
        const v = Math.floor(Math.random() * 255);
        img.data[i] = v;
        img.data[i + 1] = v;
        img.data[i + 2] = v;
        img.data[i + 3] = 255;
      }
      ctx.putImageData(img, 0, 0);
    } catch (_) {}
  }

  function playChime(kind) {
    if (!state.soundOn) return;
    try {
      const Ctx = window.AudioContext || window.webkitAudioContext;
      if (!Ctx) return;
      const ctx = new Ctx();
      const now = ctx.currentTime;
      const freqs = kind === "welcome" ? [440, 554.37, 659.25] : kind === "done" ? [523.25, 659.25, 783.99] : [587.33];
      freqs.forEach((f, idx) => {
        const osc = ctx.createOscillator();
        const gain = ctx.createGain();
        osc.type = "sine";
        osc.frequency.setValueAtTime(f, now + idx * 0.06);
        gain.gain.setValueAtTime(0.0001, now + idx * 0.06);
        gain.gain.exponentialRampToValueAtTime(0.04, now + idx * 0.06 + 0.03);
        gain.gain.exponentialRampToValueAtTime(0.0001, now + idx * 0.06 + 0.42);
        osc.connect(gain);
        gain.connect(ctx.destination);
        osc.start(now + idx * 0.06);
        osc.stop(now + idx * 0.06 + 0.45);
      });
    } catch (_) {}
  }

  function startAurora() {
    const canvas = $("aurora-canvas");
    if (!canvas || !canvas.getContext) return;
    let ctx = null;
    try { ctx = canvas.getContext("2d"); } catch (_) { return; }
    if (!ctx) return;

    const reduced = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const blobs = [
      { x: 0.25, y: 0.28, r: 0.55, c: "rgba(38, 102, 255, 0.38)", sx: 0.31, sy: 0.23 },
      { x: 0.74, y: 0.34, r: 0.50, c: "rgba(116, 86, 255, 0.30)", sx: -0.27, sy: 0.29 },
      { x: 0.52, y: 0.75, r: 0.58, c: "rgba(28, 186, 232, 0.24)", sx: 0.19, sy: -0.25 },
      { x: 0.50, y: 0.46, r: 0.44, c: "rgba(75, 132, 255, 0.22)", sx: -0.21, sy: -0.17 },
    ];
    const sparks = Array.from({ length: 18 }, (_, i) => ({
      x: ((i * 73) % 100) / 100,
      y: ((i * 41) % 100) / 100,
      r: 1 + (i % 3) * 0.7,
      speed: 0.15 + (i % 5) * 0.06,
      phase: i * 0.9,
    }));
    const render = (tMs) => {
      const w = canvas.width = canvas.offsetWidth || 1000;
      const h = canvas.height = canvas.offsetHeight || 654;
      ctx.clearRect(0, 0, w, h);
      const t = reduced ? 0 : tMs * 0.00045;
      for (const b of blobs) {
        const cx = (b.x + Math.sin(t * b.sx * 3.1) * 0.09) * w;
        const cy = (b.y + Math.cos(t * b.sy * 3.1) * 0.08) * h;
        const rad = b.r * Math.max(w, h);
        const g = ctx.createRadialGradient(cx, cy, 0, cx, cy, rad);
        g.addColorStop(0, b.c);
        g.addColorStop(1, "rgba(16, 19, 28, 0)");
        ctx.fillStyle = g;
        ctx.fillRect(0, 0, w, h);
      }
      for (const sp of sparks) {
        const px = ((sp.x + Math.sin(t * sp.speed + sp.phase) * 0.03) * w);
        const py = ((sp.y - (t * sp.speed * 0.25)) % 1 + 1) % 1 * h;
        const alpha = 0.2 + 0.35 * (0.5 + 0.5 * Math.sin(t * 2 + sp.phase));
        ctx.fillStyle = `rgba(175, 210, 255, ${alpha.toFixed(2)})`;
        ctx.beginPath();
        ctx.arc(px, py, sp.r, 0, Math.PI * 2);
        ctx.fill();
      }
      if (!reduced && state.phase === "welcome") {
        auroraRAF = requestAnimationFrame(render);
      }
    };
    cancelAnimationFrame(auroraRAF);
    auroraRAF = requestAnimationFrame(render);
  }

  function runWelcomeBloomSequence() {
    stopPermPolling();
    state.phase = "welcome";
    $("onboarding-window").classList.remove("finishing");
    $("welcome-layer").classList.remove("exiting");
    $("liquid-portal").classList.remove("flood");

    const mark = $("hero-brand-mark");
    const hw1 = $("hw-1");
    const hw2 = $("hw-2");
    const sub = $("welcome-sub");
    const cta = $("welcome-cta");
    const meta = $("welcome-meta");
    [mark, hw1, hw2, sub, cta, meta].forEach((n) => n.classList.remove("revealed", "in"));

    startAurora();
    setTimeout(() => mark.classList.add("revealed"), 60);
    setTimeout(() => hw1.classList.add("in"), 160);
    setTimeout(() => hw2.classList.add("in"), 260);
    setTimeout(() => sub.classList.add("in"), 360);
    setTimeout(() => cta.classList.add("in"), 460);
    setTimeout(() => meta.classList.add("in"), 540);
  }

  function triggerPortalAndDock() {
    if (state.phase !== "welcome") return;
    playChime("welcome");
    $("liquid-portal").classList.add("flood");

    const fromRect = $("hero-brand-mark").getBoundingClientRect();
    const toRect = $("header-brand-icon").getBoundingClientRect();
    const canAnimateFlight = fromRect.width > 0 && toRect.width > 0;

    let flyer = null;
    if (canAnimateFlight) {
      flyer = h("div", { class: "flying-icon" });
      flyer.style.left = `${fromRect.left}px`;
      flyer.style.top = `${fromRect.top}px`;
      flyer.style.width = `${fromRect.width}px`;
      flyer.style.height = `${fromRect.height}px`;
      const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      svg.setAttribute("viewBox", "0 0 24 24");
      const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
      path.setAttribute("d", "M9 10.5v3M12 8v8M15 10.5v3");
      svg.append(path);
      flyer.append(svg);
      document.body.append(flyer);
      $("header-brand-icon").style.opacity = "0";
      requestAnimationFrame(() => {
        requestAnimationFrame(() => {
          flyer.style.left = `${toRect.left}px`;
          flyer.style.top = `${toRect.top}px`;
          flyer.style.width = `${toRect.width}px`;
          flyer.style.height = `${toRect.height}px`;
          flyer.style.borderRadius = "8px";
        });
      });
    }

    $("welcome-layer").classList.add("exiting");
    cancelAnimationFrame(auroraRAF);
    state.phase = "steps";
    renderAll();

    if (flyer) {
      setTimeout(() => {
        flyer.remove();
        $("header-brand-icon").style.opacity = "1";
        $("header-brand-icon").classList.add("dock-pulse");
        setTimeout(() => $("header-brand-icon").classList.remove("dock-pulse"), 550);
      }, 590);
    }
  }

  async function finishOnboarding(openHub) {
    stopPermPolling();
    clearInterval(waveTimer);
    try {
      await invoke("complete_onboarding", { openHub });
    } catch (_) {}
  }

  function triggerMenuBarFinale() {
    playChime("done");
    stopPermPolling();
    const iconEl = $("completion-icon");
    const fromRect = iconEl ? iconEl.getBoundingClientRect() : null;
    if (!fromRect || fromRect.width === 0) {
      finishOnboarding(false);
      return;
    }
    const cx = window.innerWidth - 64;
    const cy = 12;

    const flyer = h("div", { class: "flying-icon" });
    flyer.style.left = `${fromRect.left}px`;
    flyer.style.top = `${fromRect.top}px`;
    flyer.style.width = `${fromRect.width}px`;
    flyer.style.height = `${fromRect.height}px`;
    flyer.style.borderRadius = "15px";
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
    path.setAttribute("d", "M9 10.5v3M12 8v8M15 10.5v3");
    svg.append(path);
    flyer.append(svg);
    document.body.append(flyer);

    $("onboarding-window").classList.add("finishing");
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        flyer.style.left = `${cx - 10}px`;
        flyer.style.top = `${cy - 10}px`;
        flyer.style.width = "20px";
        flyer.style.height = "20px";
        flyer.style.borderRadius = "6px";
        flyer.style.opacity = "0.2";
      });
    });

    setTimeout(() => {
      flyer.remove();
      const r1 = h("div", { class: "finale-ripple" });
      r1.style.left = `${cx}px`;
      r1.style.top = `${cy}px`;
      const r2 = h("div", { class: "finale-ripple echo" });
      r2.style.left = `${cx}px`;
      r2.style.top = `${cy}px`;
      document.body.append(r1, r2);
      setTimeout(() => {
        r1.remove();
        r2.remove();
        finishOnboarding(false);
      }, 360);
    }, 520);
  }

  function runStep1Simulation() {
    if (state.step1Stage === "recording" || state.step1Stage === "processing") return;
    state.step1Stage = "recording";
    state.typedText = "";
    state.completedChallenges.add("hold_key");
    renderAll();

    clearInterval(waveTimer);
    waveTimer = setInterval(() => {
      document.querySelectorAll(".sim-wave i").forEach((bar) => {
        bar.style.height = `${4 + Math.floor(Math.random() * 14)}px`;
      });
    }, 90);

    setTimeout(() => {
      if (state.step1Stage !== "recording") return;
      clearInterval(waveTimer);
      state.step1Stage = "processing";
      state.completedChallenges.add("transcribe");
      renderAll();

      setTimeout(() => {
        if (state.step1Stage !== "processing") return;
        state.step1Stage = "done";
        state.typedText = state.lang === "pt"
          ? "Reunião de produto amanhã às 10h para revisar o novo onboarding do FlowLocal."
          : "Product review tomorrow at 10am to test the new FlowLocal onboarding.";
        state.completedChallenges.add("paste");
        playChime("step");
        renderAll();
      }, 900);
    }, 1600);
  }

  function applyPermissionsPayload(res) {
    if (!res) return;
    state.axStatus = Boolean(res.accessibility);
    state.micStatus = res.microphone || "not_asked";
    state.quarantined = Boolean(res.quarantined);
    if (state.micStatus === "granted") state.completedChallenges.add("grant_mic");
    else state.completedChallenges.delete("grant_mic");
    if (state.axStatus) state.completedChallenges.add("grant_ax");
    else state.completedChallenges.delete("grant_ax");
    if (state.phase === "steps" && state.step === 3) {
      renderLeftPanel();
      renderMockStage();
      renderStepRail();
    }
  }

  async function refreshPermissions() {
    try {
      const res = await invoke("permissions_status");
      applyPermissionsPayload(res);
    } catch (_) {}
  }

  async function loadInitialState() {
    try {
      const info = await invoke("settings_get");
      if (info && info.settings) {
        state.pttKey = info.settings.ptt_key || "fn";
        state.activationMode = info.settings.shortcut_activation || "push_to_talk";
        state.languages = new Set(info.settings.languages || []);
        if (!browserLang.startsWith("pt") && info.settings.languages && info.settings.languages[0] === "pt") {
          state.lang = "pt";
        }
      }
    } catch (_) {}
    await refreshPermissions();
    renderAll();
  }

  async function persistSetting(key, value) {
    try {
      await invoke("settings_set", { key, value });
    } catch (_) {}
  }

  function renderLanguageStrings() {
    const t = I18N[state.lang];
    const ptt = PTT_LABELS[state.pttKey] || "fn";
    $("lang-label").textContent = t.langName;
    $("hw-1").textContent = t.welcomeWords[0];
    $("hw-2").textContent = `${t.welcomeWords[1]}.`;
    $("welcome-sub").textContent = t.welcomeSub;
    $("welcome-cta-text").textContent = t.welcomeCta;
    $("welcome-enter-hint").textContent = t.pressEnter;
    $("welcome-sound-toggle").textContent = state.soundOn ? t.soundOn : t.soundOff;
    $("btn-skip").textContent = t.skip;
    $("demo-overline-text").textContent = t.demoOverline;
    $("esc-label").textContent = t.closeHint;
    $("privacy-band-overline").textContent = t.privacyOverline;
    $("pp-1-t").textContent = t.pp[0][0]; $("pp-1-d").textContent = t.pp[0][1];
    $("pp-2-t").textContent = t.pp[1][0]; $("pp-2-d").textContent = t.pp[1][1];
    $("pp-3-t").textContent = t.pp[2][0]; $("pp-3-d").textContent = t.pp[2][1];
    $("comp-overline").textContent = t.compOverline;
    $("comp-title").textContent = t.compTitle;
    $("comp-sub").textContent = t.compSub;
    $("comp-cta").textContent = t.compCta;
    $("comp-esc-hint").textContent = t.compEsc;
    $("b1-key").textContent = ptt;
    $("b1-t").textContent = t.bento[0][0]; $("b1-d").textContent = t.bento[0][1];
    $("b2-t").textContent = t.bento[1][0]; $("b2-d").textContent = t.bento[1][1];
    $("b3-t").textContent = t.bento[2][0]; $("b3-d").textContent = t.bento[2][1];
    $("b4-t").textContent = t.bento[3][0]; $("b4-d").textContent = t.bento[3][1];
    $("comp-prefs").textContent = t.pills[0];
    $("comp-review").textContent = t.pills[1];
  }

  function renderStepRail() {
    const t = I18N[state.lang];
    const rail = $("step-rail");
    rail.classList.toggle("hidden-rail", state.phase === "completion");
    const nodes = [];
    t.steps.forEach((s, idx) => {
      const isCurrent = idx === state.step;
      const isDone = idx < state.step || s.challenges.every((c) => state.completedChallenges.has(c.id));
      const cls = `step-node ${isCurrent ? "active" : isDone ? "done" : ""}`;
      nodes.push(h("button", {
        class: cls,
        "data-step": String(idx),
        onclick: () => goToStep(idx),
      }, [
        h("span", { class: "step-circle", text: isDone && !isCurrent ? "✓" : String(idx + 1) }),
        h("span", { text: s.short }),
      ]));
      if (idx < t.steps.length - 1) {
        nodes.push(h("span", { class: `step-connector ${idx < state.step ? "done" : ""}` }));
      }
    });
    rail.replaceChildren(...nodes);
  }

  function renderLeftPanel() {
    const t = I18N[state.lang];
    const step = t.steps[state.step];
    const ptt = PTT_LABELS[state.pttKey] || "fn";
    $("step-overline").textContent = t.stepIndicator(state.step + 1, t.steps.length);
    $("step-title").textContent = step.title;
    $("step-subtitle").textContent = step.subtitle;
    $("step-tip").textContent = step.tip;

    $("challenges-list").replaceChildren(...step.challenges.map((c) => {
      const done = state.completedChallenges.has(c.id);
      const checkSvg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      checkSvg.setAttribute("viewBox", "0 0 16 16");
      const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
      p.setAttribute("d", "M3.5 8.5 6.5 11.5 12.5 4.5");
      checkSvg.append(p);
      const keys = c.keys.map((k) => (k === "fn" ? ptt : k));
      return h("div", { class: `challenge-row ${done ? "done" : ""}`, "data-challenge": c.id }, [
        h("span", { class: "challenge-check" }, [checkSvg]),
        h("span", { class: "challenge-label", text: c.label }),
        h("span", { class: "kbd-group" }, keys.map((k) => h("span", { class: "kbd", text: k }))),
      ]);
    }));

    let promptText = step.prompts.ready;
    if (state.step === 0) promptText = step.prompts[state.step1Stage];
    else if (state.step === 1 && state.completedChallenges.has("pick_mode") && state.completedChallenges.has("pick_lang")) promptText = step.prompts.done;
    else if (state.step === 2 && state.dictApplied && state.finderRevealed) promptText = step.prompts.done;
    else if (state.step === 3 && state.micStatus === "granted" && state.axStatus) promptText = step.prompts.done;

    $("demo-prompt").textContent = promptText;
    $("privacy-band").hidden = state.step !== 3;
    $("btn-continue-label").textContent = state.step === 3 ? t.finish : t.continue;
  }

  function renderMockStage() {
    const host = $("mock-host");
    const body = $("stage-body");
    const pt = state.lang === "pt";
    const ptt = PTT_LABELS[state.pttKey] || "fn";
    host.classList.toggle("dark-stage", state.step === 3);
    $("mock-menubar-app").textContent = state.step === 3 ? "System Settings" : state.step === 2 ? "FlowLocal Hub" : "Notes";

    if (state.step === 0) {
      const win = h("div", { class: "mock-app-win" }, [
        h("div", { class: "mock-win-titlebar" }, [
          h("div", { class: "traffic-lights" }, [h("i", { class: "tl-r" }), h("i", { class: "tl-y" }), h("i", { class: "tl-g" })]),
          h("span", { class: "mock-win-title", text: "Notes — Quick Note" }),
          h("span", { class: "mock-win-sub", text: "Local Clipboard Ready" }),
        ]),
        h("div", { class: "mock-notes-content" }, [
          h("div", { class: "mock-notes-heading", text: pt ? "Anotações de Reunião" : "Meeting Notes" }),
          h("span", { text: pt ? "Pauta: " : "Agenda: " }),
          state.typedText ? h("span", { class: "typed-text", text: state.typedText }) : null,
          h("span", { class: "cursor-caret" }),
        ]),
      ]);

      const fb = h("div", { class: `sim-flowbar ${state.step1Stage}` });
      if (state.step1Stage === "idle" || state.step1Stage === "ready" || state.step1Stage === "done") {
        fb.className = "sim-flowbar idle";
      } else if (state.step1Stage === "recording") {
        fb.append(
          h("span", { class: "sim-rec-dot" }),
          h("div", { class: "sim-wave" }, Array.from({ length: 12 }, () => h("i"))),
          h("span", { class: "sim-bar-tag", text: ptt }),
        );
      } else if (state.step1Stage === "processing") {
        fb.append(h("div", { class: "sim-dots" }, [h("i"), h("i"), h("i")]), h("span", { class: "sim-bar-tag", text: "Whisper" }));
      }

      const simBtn = h("button", {
        id: "sim-dictation-btn",
        class: "stage-btn primary",
        text: state.step1Stage === "recording" ? (pt ? "Gravando…" : "Listening…")
          : state.step1Stage === "processing" ? (pt ? "Transcrevendo…" : "Transcribing…")
          : state.step1Stage === "done" ? (pt ? "↻ Testar Novamente" : "↻ Replay Dictation")
          : (pt ? `🎙 Simular Ditado (${ptt})` : `🎙 Simulate Dictation (${ptt})`),
        onclick: runStep1Simulation,
      });

      body.replaceChildren(win, h("div", { class: "sim-flowbar-wrap" }, [fb, simBtn]));
      return;
    }

    if (state.step === 1) {
      const modes = [
        ["push_to_talk", pt ? `Push to talk (Segurar ${ptt})` : `Push to talk (Hold ${ptt})`, pt ? "Pressione e segure para falar; solte para colar." : "Hold to speak, release to paste."],
        ["hold_or_toggle", pt ? "Hold or tap (Segurar ou tocar)" : "Hold or tap", pt ? "Segure para ditar rápido ou dê um toque curto para travar." : "Hold for short notes or tap once to lock."],
        ["toggle", pt ? "Tap to toggle (Toque para ligar/desligar)" : "Tap to toggle", pt ? "Um toque inicia, outro toque finaliza." : "Tap once to start, tap again to finish."],
      ];
      const grid = h("div", { class: "mode-grid" }, [
        ...modes.map(([id, title, desc]) => h("button", {
          class: `mode-card ${state.activationMode === id ? "selected" : ""}`,
          "data-mode": id,
          onclick: () => {
            state.activationMode = id;
            state.completedChallenges.add("pick_mode");
            persistSetting("shortcut_activation", id);
            renderAll();
          },
        }, [
          h("div", {}, [h("strong", { text: title }), h("span", { text: desc })]),
          h("span", { class: "mode-check", text: state.activationMode === id ? "✓" : "" }),
        ])),
        h("div", { class: "mode-card col-card" }, [
          h("strong", { text: pt ? "Idiomas Whisper (multi-seleção offline)" : "Whisper Languages (offline multi-select)" }),
          h("div", { class: "lang-pills" }, [
            ["pt", "Português"], ["en", "English"], ["es", "Español"], ["auto", pt ? "Auto-detectar" : "Auto-detect"],
          ].map(([code, lbl]) => h("button", {
            class: `lang-pill ${code === "auto" ? (state.languages.size === 0 ? "active" : "") : (state.languages.has(code) ? "active" : "")}`,
            "data-lang": code,
            onclick: () => {
              if (code === "auto") state.languages.clear();
              else if (state.languages.has(code)) state.languages.delete(code);
              else state.languages.add(code);
              state.completedChallenges.add("pick_lang");
              persistSetting("languages", [...state.languages]);
              renderAll();
            },
            text: lbl,
          }))),
        ]),
        h("div", { class: "stage-btn-row" }, [
          h("button", {
            class: "stage-btn light",
            text: state.secureInputPreview
              ? (pt ? "⚠ Secure Input Ativo (prévia)" : "⚠ Secure Input Active (preview)")
              : (pt ? "Prévia de aviso Secure Input" : "Preview Secure Input Notice"),
            onclick: () => { state.secureInputPreview = !state.secureInputPreview; renderAll(); },
          }),
        ]),
      ]);
      if (state.secureInputPreview) {
        grid.append(h("div", {
          class: "secure-banner",
          text: pt
            ? "Secure Input ativo em outro app (ex.: 1Password/Terminal). Atalhos globais ficam protegidos até fechar."
            : "Secure Input is active in another app. Global shortcuts stay paused until it closes.",
        }));
      }
      body.replaceChildren(grid);
      return;
    }

    if (state.step === 2) {
      const card = h("div", { class: "mock-app-win" }, [
        h("div", { class: "mock-win-titlebar" }, [
          h("div", { class: "traffic-lights" }, [h("i", { class: "tl-r" }), h("i", { class: "tl-y" }), h("i", { class: "tl-g" })]),
          h("span", { class: "mock-win-title", text: "FlowLocal — Dictionary & Snippets" }),
          h("span", { class: "mock-win-sub ok", text: "SQLite Local" }),
        ]),
        h("div", { class: "dict-body" }, [
          h("div", { class: "dict-box" }, [
            h("div", { class: "dict-label", text: pt ? "ÁUDIO TRANSCRITO BRUTO" : "RAW WHISPER TRANSCRIPT" }),
            h("div", { class: "dict-quote", text: pt ? "“falar com flow local enviar meu link agenda”" : "“talk to flow local send my booking link”" }),
          ]),
          h("div", { class: `dict-box ${state.dictApplied ? "applied" : ""}` }, [
            h("div", { class: "dict-label accent", text: pt ? "SAÍDA APÓS DICIONÁRIO + SNIPPET" : "OUTPUT AFTER DICTIONARY + SNIPPET" }),
            h("div", {
              class: "dict-quote",
              text: state.dictApplied
                ? (pt ? "“Falar com FlowLocal — Segue meu link de agenda!”" : "“Talk to FlowLocal — Here is my booking link!”")
                : (pt ? "Clique abaixo para aplicar a regra inteligente…" : "Click below to apply smart replacement…"),
            }),
          ]),
          h("div", { class: "stage-btn-row" }, [
            h("button", {
              id: "btn-smart-rewrite",
              class: "stage-btn primary",
              text: pt ? "✦ Executar Correção + Snippet" : "✦ Run Smart Rewrite",
              onclick: () => {
                state.dictApplied = true;
                state.completedChallenges.add("test_dict");
                state.completedChallenges.add("test_snippet");
                playChime("step");
                renderAll();
              },
            }),
            h("button", {
              id: "btn-finder-preview",
              class: "stage-btn light",
              text: pt ? "📁 Revelar .wav no Finder" : "📁 Reveal .wav in Finder",
              onclick: () => {
                state.finderRevealed = true;
                state.completedChallenges.add("test_finder");
                renderAll();
              },
            }),
          ]),
          state.finderRevealed ? h("div", { class: "finder-preview" }, [
            h("span", { text: "Finder → ~/Library/Application Support/FlowLocal/audio/dictation-01.wav" }),
            h("span", { class: "finder-ok", text: "✓" }),
          ]) : null,
        ]),
      ]);
      body.replaceChildren(card);
      return;
    }

    // Step 4: Live OS Permissions
    const micPill = state.micStatus === "granted"
      ? [pt ? "Concedida" : "Granted", "granted"]
      : state.micStatus === "denied"
        ? [pt ? "Negada — Abrir Ajustes" : "Denied — Open Settings", "blocked"]
        : [pt ? "Ação Necessária" : "Needs Action", ""];
    const axPill = state.axStatus
      ? [pt ? "Concedida" : "Granted", "granted"]
      : [pt ? "Ação Necessária" : "Needs Action", ""];

    const micCard = h("div", { class: `perm-card ${state.micStatus === "granted" ? "granted" : ""}` }, [
      h("div", { class: "perm-card-head" }, [
        h("div", { class: "perm-title-wrap" }, [
          h("strong", { text: pt ? "Microfone" : "Microphone" }),
          h("span", { class: "perm-badge", text: pt ? "OBRIGATÓRIO" : "REQUIRED" }),
        ]),
        h("span", { id: "mic-status-pill", class: `perm-status-pill ${micPill[1]}`, text: micPill[0] }),
      ]),
      h("p", { class: "perm-promise", text: pt ? "Captura sua voz localmente quando você segura o atalho." : "Captures your voice locally only while you hold your shortcut." }),
      h("ul", { class: "perm-assurances" }, [
        h("li", { text: pt ? "• Só grava enquanto a barra de ditado está ativa." : "• Only records while the Flow Bar is active." }),
        h("li", { text: pt ? "• Processamento Whisper 100% offline no dispositivo." : "• Whisper processing runs 100% offline on-device." }),
      ]),
      h("div", { class: "perm-card-actions" }, [
        h("button", {
          id: "btn-grant-mic",
          class: `stage-btn ${state.micStatus === "granted" ? "light" : "primary"}`,
          text: state.micStatus === "granted" ? (pt ? "✓ Microfone Liberado" : "✓ Microphone Allowed")
            : state.micStatus === "denied" ? (pt ? "Abrir Ajustes > Microfone…" : "Open System Settings > Mic…")
            : (pt ? "Permitir Microfone…" : "Allow Microphone…"),
          onclick: async () => {
            try { applyPermissionsPayload(await invoke("request_microphone_permission")); } catch (_) {}
          },
        }),
      ]),
    ]);

    const axCard = h("div", { class: `perm-card ${state.axStatus ? "granted" : ""}` }, [
      h("div", { class: "perm-card-head" }, [
        h("div", { class: "perm-title-wrap" }, [
          h("strong", { text: pt ? "Acessibilidade" : "Accessibility" }),
          h("span", { class: "perm-badge", text: pt ? "ATALHO & COLAR" : "HOTKEY & PASTE" }),
        ]),
        h("span", { id: "ax-status-pill", class: `perm-status-pill ${axPill[1]}`, text: axPill[0] }),
      ]),
      h("p", { class: "perm-promise", text: pt ? `Escuta a tecla ${ptt} globalmente e envia ⌘V no campo focado.` : `Listens for global ${ptt} hotkey and posts ⌘V at your cursor.` }),
      h("ul", { class: "perm-assurances" }, [
        h("li", { text: pt ? "• Nunca lê senhas (respeita Secure Input do macOS)." : "• Never reads passwords (respects macOS Secure Input)." }),
        h("li", { text: pt ? "• Detecção automática assim que você ativar nos Ajustes." : "• Automatically detected as soon as you toggle it in Settings." }),
      ]),
      h("div", { class: "perm-card-actions" }, [
        h("button", {
          id: "btn-grant-ax",
          class: `stage-btn ${state.axStatus ? "light" : "primary"}`,
          text: state.axStatus ? (pt ? "✓ Acessibilidade Liberada" : "✓ Accessibility Allowed")
            : (pt ? "Abrir Ajustes > Acessibilidade…" : "Allow Accessibility…"),
          onclick: async () => {
            state.showOsGuide = true;
            renderMockStage();
            try { applyPermissionsPayload(await invoke("request_accessibility_permission")); } catch (_) {}
          },
        }),
        h("button", {
          id: "btn-toggle-os-guide",
          class: "glass-chip",
          text: state.showOsGuide ? (pt ? "Ocultar Guia" : "Hide Guide") : (pt ? "Como habilitar" : "How to enable"),
          onclick: () => { state.showOsGuide = !state.showOsGuide; renderMockStage(); },
        }),
      ]),
    ]);

    const items = [micCard, axCard];

    if (state.quarantined) {
      items.push(h("div", {
        class: "quarantine-alert",
        text: pt
          ? "Este app ainda possui a flag de quarentena do macOS. Reinstale pelo install.sh ou remova a quarentena antes de conceder Acessibilidade."
          : "This build still has the macOS quarantine flag. Reinstall with install.sh or remove quarantine before granting Accessibility.",
      }));
    }

    if (state.showOsGuide) {
      items.push(h("div", { class: "mock-sys-settings" }, [
        h("div", { class: "mock-win-titlebar" }, [
          h("div", { class: "traffic-lights" }, [h("i", { class: "tl-r" }), h("i", { class: "tl-y" }), h("i", { class: "tl-g" })]),
          h("span", { class: "mock-sys-title", text: "System Settings → Privacy & Security → Accessibility" }),
          h("span", { class: "mock-sys-poll", text: pt ? "Checagem ativa" : "Auto-detect on" }),
        ]),
        h("div", { class: "mock-sys-row" }, [
          h("div", {}, [
            h("strong", { text: "FlowLocal.app" }),
            h("div", {
              class: "mock-sys-sub",
              text: pt
                ? "1. Autentique com Touch ID  2. Ative a chave ao lado de FlowLocal"
                : "1. Unlock with Touch ID  2. Toggle the switch next to FlowLocal",
            }),
          ]),
          h("div", { class: `mock-switch ${state.axStatus ? "on" : ""}`, "aria-hidden": "true" }),
        ]),
      ]));
    }

    body.replaceChildren(h("div", { class: "perm-cards-stack" }, items));
  }

  function goToStep(idx) {
    state.step = Math.max(0, Math.min(3, idx));
    if (state.step === 3 && state.phase === "steps") startPermPolling();
    else stopPermPolling();
    renderAll();
  }

  function renderAll() {
    renderLanguageStrings();
    renderStepRail();
    const showCompletion = state.phase === "completion";
    $("split-layout").hidden = showCompletion;
    $("completion-view").hidden = !showCompletion;
    if (!showCompletion && state.phase === "steps") {
      renderLeftPanel();
      renderMockStage();
    }
  }

  $("welcome-cta").addEventListener("click", triggerPortalAndDock);
  $("welcome-sound-toggle").addEventListener("click", () => {
    state.soundOn = !state.soundOn;
    renderLanguageStrings();
  });
  $("replay-welcome-btn").addEventListener("click", runWelcomeBloomSequence);
  $("welcome-close").addEventListener("click", () => finishOnboarding(true));
  $("close-btn").addEventListener("click", () => finishOnboarding(true));

  $("lang-btn").addEventListener("click", () => {
    state.lang = state.lang === "pt" ? "en" : "pt";
    renderAll();
  });

  $("demo-status-card").addEventListener("click", () => {
    if (state.step === 0) runStep1Simulation();
    else if (state.step === 1) { state.completedChallenges.add("pick_mode"); state.completedChallenges.add("pick_lang"); renderAll(); }
    else if (state.step === 2) { state.dictApplied = true; state.finderRevealed = true; state.completedChallenges.add("test_dict"); state.completedChallenges.add("test_snippet"); state.completedChallenges.add("test_finder"); renderAll(); }
    else if (state.step === 3) { state.showOsGuide = true; refreshPermissions(); renderMockStage(); }
  });

  $("btn-skip").addEventListener("click", () => {
    if (state.step < 3) goToStep(state.step + 1);
    else { stopPermPolling(); state.phase = "completion"; renderAll(); }
  });
  $("btn-continue").addEventListener("click", () => {
    if (state.step < 3) goToStep(state.step + 1);
    else { stopPermPolling(); state.phase = "completion"; playChime("done"); renderAll(); }
  });

  $("comp-review").addEventListener("click", () => { state.phase = "steps"; goToStep(0); });
  $("comp-prefs").addEventListener("click", () => finishOnboarding(true));
  $("btn-start-using").addEventListener("click", triggerMenuBarFinale);

  document.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      if (state.phase === "welcome") triggerPortalAndDock();
      else if (state.phase === "steps") $("btn-continue").click();
      else if (state.phase === "completion") triggerMenuBarFinale();
    } else if (e.key === "Escape") {
      if (state.phase === "completion") { state.phase = "steps"; goToStep(3); }
      else finishOnboarding(true);
    }
  });

  if (tauri && tauri.event && tauri.event.listen) {
    tauri.event.listen("onboarding:reset", () => {
      state.step = 0;
      runWelcomeBloomSequence();
      loadInitialState();
    });
  }

  drawGrain();
  renderAll();
  runWelcomeBloomSequence();
  window.flowlocalOnboardingReady = loadInitialState();
})();
