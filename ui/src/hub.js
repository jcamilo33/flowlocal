"use strict";
// Hub window: Dictation, Dictionary, Snippets and Settings. All data comes
// from the Rust side through `invoke`; this file only renders and forwards.
(() => {
  const tauri = window.__TAURI__;
  const invoke = (cmd, args) => tauri.core.invoke(cmd, args);
  const $ = (id) => document.getElementById(id);

  const PTT_KEYS = [["fn", "fn"], ["right_option", "Right Option"], ["right_command", "Right Command"]];
  const ACTIVATIONS = [
    ["push_to_talk", "Push to talk"],
    ["hold_or_toggle", "Hold or tap"],
    ["toggle", "Tap to toggle"],
  ];
  const UNLOAD_OPTIONS = [
    ["120", "2 minutes"],
    ["300", "5 minutes"],
    ["900", "15 minutes"],
    ["1800", "30 minutes"],
    ["0", "Always (faster startup)"],
  ];
  // Same codes, same order as SUPPORTED_LANGUAGES in crates/core/src/settings.rs.
  const LANGUAGES = [
    ["pt", "Portuguese (Português)"], ["en", "English"], ["es", "Spanish (Español)"], ["fr", "French (Français)"],
    ["de", "German (Deutsch)"], ["it", "Italian (Italiano)"], ["nl", "Dutch (Nederlands)"], ["pl", "Polish (Polski)"],
    ["ru", "Russian (Русский)"], ["uk", "Ukrainian (Українська)"], ["tr", "Turkish (Türkçe)"], ["ar", "Arabic (العربية)"],
    ["hi", "Hindi (हिन्दी)"], ["zh", "Chinese (中文)"], ["ja", "Japanese (日本語)"], ["ko", "Korean (한국어)"],
  ];
  const ANY_LANGUAGE = "Any language (auto-detect)";
  const ERRORS = {
    empty_phrase: "Enter a word or phrase",
    duplicate_phrase: "This entry already exists",
    empty_replacement: "Enter the text to insert",
  };
  const LISTS = {
    dictionary: { kind: "word", title: "Dictionary", empty: "No words yet", add: "Add to dictionary", edit: "Edit word" },
    snippets: { kind: "snippet", title: "Snippets", empty: "No snippets yet", add: "Add snippet", edit: "Edit snippet" },
  };

  let info = { settings: {}, version: "", permissions_ok: true, default_microphone: null };
  const updateState = { busy: false, status: null, error: null };
  const history = { query: "", groups: [], next: null, loading: false, seq: 0 };
  const list = { page: "dictionary", query: "", sort: "recent", seq: 0 };

  const el = (tag, props = {}, children = []) => {
    const node = document.createElement(tag);
    for (const [k, v] of Object.entries(props)) {
      if (k === "class") node.className = v;
      else if (k === "text") node.textContent = v;
      else if (k.startsWith("data-") || k.startsWith("aria-") || k === "role" || k === "for") node.setAttribute(k, v);
      else node[k] = v;
    }
    for (const child of children) node.append(child);
    return node;
  };
  const icon = (name) => {
    const ns = "http://www.w3.org/2000/svg";
    const svg = document.createElementNS(ns, "svg");
    svg.setAttribute("class", "icon");
    const use = document.createElementNS(ns, "use");
    use.setAttribute("href", `#i-${name}`);
    svg.append(use);
    return svg;
  };
  const errorCode = (err) => (typeof err === "string" ? err : (err && (err.code || err.message)) || "error");

  // ---- toast -------------------------------------------------------------
  let toastTimer = null;
  function toast(text) {
    $("toast-text").textContent = text;
    $("toast").hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => { $("toast").hidden = true; }, 2500);
  }

  // ---- dialog ------------------------------------------------------------
  let dialogClose = null;
  function openDialog(title, body, actions, onClose) {
    closeDialog();
    $("dialog-title").textContent = title;
    $("dialog-body").replaceChildren(...body);
    $("dialog-actions").replaceChildren(...actions);
    setDialogError(null);
    $("dialog").hidden = false;
    dialogClose = onClose || null;
    const first = $("dialog-body").querySelector("input, textarea");
    if (first) first.focus();
  }
  function closeDialog() {
    if ($("dialog").hidden) return;
    $("dialog").hidden = true;
    const done = dialogClose;
    dialogClose = null;
    if (done) done();
  }
  function setDialogError(text) {
    $("dialog-error").textContent = text || "";
    $("dialog-error").hidden = !text;
  }
  function confirmDialog(title, confirmLabel) {
    return new Promise((resolve) => {
      let answer = false;
      const cancel = el("button", { class: "btn btn-plain", text: "Cancel", "data-action": "cancel", onclick: closeDialog });
      const ok = el("button", {
        class: "btn btn-danger", text: confirmLabel, "data-action": "confirm",
        onclick: () => { answer = true; closeDialog(); },
      });
      openDialog(title, [], [cancel, ok], () => resolve(answer));
    });
  }
  function chooseDialog(title, options, current) {
    return new Promise((resolve) => {
      let answer = null;
      const body = options.map(([value, label]) => el("button", {
        class: "option", role: "menuitemradio", "data-value": value, "aria-checked": String(value === current),
        onclick: () => { answer = value; closeDialog(); },
      }, [el("span", { text: label }), icon("check")]));
      const cancel = el("button", { class: "btn btn-plain", text: "Cancel", "data-action": "cancel", onclick: closeDialog });
      openDialog(title, body, [cancel], () => resolve(answer));
    });
  }

  /** Several values; resolves to the checked ones in `options` order, or null on Cancel. */
  function chooseManyDialog(title, options, current, noneLabel) {
    return new Promise((resolve) => {
      let answer = null;
      const checked = new Set(current);
      const none = el("button", { class: "option", role: "menuitemcheckbox", "data-value": "" }, [el("span", { text: noneLabel }), icon("check")]);
      const items = options.map(([value, label]) =>
        el("button", { class: "option", role: "menuitemcheckbox", "data-value": value }, [el("span", { text: label }), icon("check")]));
      const paint = () => {
        none.setAttribute("aria-checked", String(checked.size === 0));
        for (const item of items) item.setAttribute("aria-checked", String(checked.has(item.dataset.value)));
      };
      none.onclick = () => { checked.clear(); paint(); };
      for (const item of items) {
        item.onclick = () => {
          const v = item.dataset.value;
          if (checked.has(v)) checked.delete(v); else checked.add(v);
          paint();
        };
      }
      paint();
      const cancel = el("button", { class: "btn btn-plain", text: "Cancel", "data-action": "cancel", onclick: closeDialog });
      const save = el("button", {
        class: "btn btn-dark", text: "Save", "data-action": "save",
        onclick: () => { answer = options.map(([v]) => v).filter((v) => checked.has(v)); closeDialog(); },
      });
      openDialog(title, [none, ...items], [cancel, save], () => resolve(answer));
    });
  }

  // ---- settings state ----------------------------------------------------
  const labelOf = (pairs, value) => (pairs.find(([v]) => v === value) || [value, value])[1];
  const pttLabel = () => labelOf(PTT_KEYS, info.settings.ptt_key || "fn");

  function effectiveTheme(theme) {
    if (theme !== "system") return theme === "dark" ? "dark" : "light";
    return window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }
  function applySettings() {
    const s = info.settings;
    const theme = effectiveTheme(s.theme);
    document.documentElement.dataset.theme = theme;
    $("toggle-theme").querySelector("use").setAttribute("href", theme === "dark" ? "#i-sun" : "#i-moon");
    document.querySelector(".select-lead use").setAttribute("href", theme === "dark" ? "#i-moon" : "#i-sun");
    document.body.classList.toggle("sidebar-closed", s.sidebar_open === false);
    $("permission-notice").hidden = info.permissions_ok !== false;
    $("secure-input-notice").hidden = info.secure_input !== true;
    const missing = info.missing_permissions || [];
    const names = missing.length === 1 ? (missing[0] === "microphone" ? "Microphone" : "Accessibility") : "Accessibility and Microphone";
    $("permission-notice").querySelector("span").textContent = `FlowLocal needs ${names} access`;
    const health = $("settings-health-notice");
    if (health) {
      const missingModel = info.model_present === false;
      const missingPerms = info.permissions_ok === false;
      health.hidden = !(missingPerms || missingModel);
      if (!health.hidden) {
        $("settings-health-title").textContent = missingPerms
          ? `FlowLocal needs ${names} access`
          : "Speech model missing";
        $("settings-health-sub").textContent = missingPerms
          ? "Shortcuts will not trigger until Accessibility and Microphone are allowed in macOS System Settings."
          : "Run install.sh to download ggml-large-v3-turbo.bin (~1.6 GB) for offline transcription.";
        $("settings-fix-permissions").hidden = !missingPerms;
      }
    }
    $("app-version").textContent = `FlowLocal v${info.version}`;
    const act = s.shortcut_activation || "push_to_talk";
    if (act === "hold_or_toggle") {
      $("shortcut-text").replaceChildren("Hold or tap ", el("kbd", { text: pttLabel() }), " to speak.");
    } else if (act === "toggle") {
      $("shortcut-text").replaceChildren("Tap ", el("kbd", { text: pttLabel() }), " to start and stop.");
    } else {
      $("shortcut-text").replaceChildren("Hold ", el("kbd", { text: pttLabel() }), " and speak.");
    }
    $("activation-text").textContent = labelOf(ACTIVATIONS, act);
    const unload = s.model_unload_secs !== undefined ? String(s.model_unload_secs) : "300";
    $("unload-text").textContent = labelOf(UNLOAD_OPTIONS, unload);
    const mic = s.microphone;
    $("microphone-text").textContent = !mic || mic === "default"
      ? (info.default_microphone ? `Auto-detect (${info.default_microphone})` : "Auto-detect")
      : micLabel(mic);
    const languages = s.languages || [];
    $("language-text").textContent = languages.length
      ? languages.map((code) => labelOf(LANGUAGES, code).replace(/ \(.*\)$/, "")).join(", ")
      : ANY_LANGUAGE;
    $("theme-select").value = s.theme || "light";
    for (const sw of document.querySelectorAll(".switch[data-key]")) {
      sw.setAttribute("aria-checked", String(Boolean(s[sw.dataset.key])));
    }
    renderUpdate();
    renderHistory();
  }
  async function loadSettings() {
    info = await invoke("settings_get");
    try {
      const cached = await invoke("update_cached");
      if (cached) updateState.status = cached;
    } catch (err) { /* optional in test/older shells */ }
    applySettings();
  }
  function renderUpdate() {
    syncUpdateIndicators();
    const text = $("update-text");
    const btn = $("check-update");
    if (!text || !btn) return;
    btn.disabled = updateState.busy;
    if (updateState.busy) {
      const installing = updateState.status && updateState.status.available;
      btn.className = installing ? "btn btn-dark" : "btn btn-soft";
      btn.textContent = installing ? "Updating…" : "Checking…";
      text.textContent = installing
        ? `Downloading and verifying v${updateState.status.latest}…`
        : "Checking jcamilo33/flowlocal-releases on GitHub…";
      return;
    }
    if (updateState.error) {
      btn.className = "btn btn-soft";
      btn.textContent = "Check for updates";
      text.textContent = `Update check failed: ${updateState.error}`;
      return;
    }
    if (updateState.status && updateState.status.available) {
      btn.className = "btn btn-dark";
      btn.textContent = `Update to v${updateState.status.latest}`;
      text.textContent = `Update available: v${updateState.status.latest} (current v${updateState.status.current})`;
      return;
    }
    btn.className = "btn btn-soft";
    btn.textContent = "Check for updates";
    text.textContent = updateState.status
      ? `Up to date (v${updateState.status.current})`
      : `Current version v${info.version} · GitHub Releases`;
  }

  function syncUpdateIndicators() {
    const avail = Boolean(updateState.status && updateState.status.available);
    const sb = $("sidebar-update");
    const sbText = $("sidebar-update-text");
    const dot = $("settings-update-dot");
    const banner = $("update-banner");
    const bannerText = $("update-banner-text");
    if (sb) {
      sb.hidden = !avail;
      if (avail && sbText) sbText.textContent = `Update v${updateState.status.latest}`;
    }
    if (banner) {
      banner.hidden = !avail;
      if (avail && bannerText) bannerText.textContent = `FlowLocal v${updateState.status.latest} is available`;
    }
    if (dot) dot.hidden = !avail;
  }

  async function handleUpdateClick() {
    if (updateState.busy) return;
    updateState.busy = true;
    updateState.error = null;
    if (updateState.status && updateState.status.available) {
      renderUpdate();
      try {
        const installed = await invoke("update_install");
        toast(`Updating to v${installed}…`);
      } catch (err) {
        updateState.busy = false;
        updateState.error = errorCode(err);
        renderUpdate();
        toast("Update failed");
      }
      return;
    }
    renderUpdate();
    try {
      updateState.status = await invoke("update_check");
    } catch (err) {
      updateState.error = errorCode(err);
    }
    updateState.busy = false;
    renderUpdate();
  }

  async function setSetting(key, value) {
    try {
      info.settings = await invoke("settings_set", { key, value });
    } catch (err) {
      toast("Could not save this setting");
    }
    applySettings();
  }

  // ---- dictation page ----------------------------------------------------
  function mergeGroups(groups) {
    for (const group of groups) {
      const last = history.groups[history.groups.length - 1];
      if (last && last.day === group.day) last.rows.push(...group.rows);
      else history.groups.push({ ...group, rows: [...group.rows] });
    }
  }
  function historyRow(row) {
    const actions = el("div", { class: "row-actions" });
    if (row.has_audio) {
      actions.append(el("button", {
        class: "icon-btn", "aria-label": "Play", "data-action": "play",
        onclick: () => invoke("history_play", { id: row.id }).catch(() => toast("Audio not available")),
      }, [icon("play")]));
    }
    actions.append(
      el("button", {
        class: "icon-btn", "aria-label": "Copy", "data-action": "copy",
        onclick: async () => {
          try { await invoke("history_copy", { id: row.id }); toast("Transcript copied"); }
          catch (err) { toast("Could not copy"); }
        },
      }, [icon("copy")]),
      el("button", {
        class: "icon-btn", "aria-label": "More actions", "data-action": "more",
        onclick: (event) => { event.stopPropagation(); openMenu(row.id, Boolean(row.has_audio), event.currentTarget); },
      }, [icon("more")]),
    );
    return el("div", { class: "row", "data-id": row.id }, [
      el("span", { class: "row-time", text: row.time_label }),
      el("p", { class: "row-text", text: row.text }),
      actions,
    ]);
  }
  function renderHistory() {
    const groups = history.groups.filter((g) => g.rows.length > 0);
    const nodes = [];
    groups.forEach((group, i) => {
      if (i > 0) nodes.push(el("span", { class: "day-title between", text: group.title }));
      nodes.push(el("div", { class: "card", "data-day": group.day }, group.rows.map(historyRow)));
    });
    $("history-list").replaceChildren(...nodes);
    $("history-first-title").textContent = groups.length ? groups[0].title : "";
    const empty = groups.length === 0 && !history.loading;
    $("history-empty").hidden = !empty;
    $("history-empty").textContent = history.query
      ? "No results found"
      : `Hold ${pttLabel()} and speak to dictate anywhere.`;
  }
  async function loadHistory(reset) {
    if (!reset && (history.loading || !history.next)) return;
    const seq = ++history.seq;
    history.loading = true;
    try {
      const page = await invoke("history_list", {
        query: history.query || null,
        before: reset ? null : history.next,
        limit: 50,
      });
      if (seq !== history.seq) return;
      if (reset) history.groups = [];
      mergeGroups(page.groups);
      history.next = page.next || null;
    } finally {
      if (seq === history.seq) history.loading = false;
    }
    renderHistory();
  }
  async function loadStats() {
    const stats = await invoke("stats_get");
    $("stat-words").textContent = stats.total_words_label;
    $("stat-wpm").textContent = String(stats.wpm);
    $("stat-streak").textContent = String(stats.day_streak);
    $("stat-wait").textContent = stats.wait_label || "–";
  }

  let menuId = null;
  // Text the user selected inside the row the menu opened from.
  let menuSelection = "";
  function openMenu(id, hasAudio, anchor) {
    closeMenu();
    menuId = id;
    const row = anchor.closest(".row");
    const sel = window.getSelection ? window.getSelection() : null;
    menuSelection = sel && sel.rangeCount && row && row.contains(sel.anchorNode) ? sel.toString().trim() : "";
    $("menu-audio").hidden = !hasAudio;
    const rect = anchor.getBoundingClientRect();
    const menu = $("menu");
    menu.style.top = `${rect.bottom + 4}px`;
    menu.hidden = false;
    menu.style.left = `${Math.max(8, rect.right - (menu.offsetWidth || 140))}px`;
    if (row) row.classList.add("menu-open");
  }
  /** Turns a misheard word into a dictionary replacement used from the next dictation on. */
  function fixWordDialog(heard) {
    const phrase = el("input", { type: "text", id: "fix-heard", value: heard });
    const replacement = el("input", { type: "text", id: "fix-correct", value: "" });
    const save = async () => {
      if (!replacement.value.trim()) { setDialogError("Enter how it should be written"); return; }
      try {
        await invoke("dictionary_save", { id: null, phrase: phrase.value, replacement: replacement.value.trim(), kind: "word" });
      } catch (err) {
        const code = errorCode(err);
        setDialogError(code === "duplicate_phrase" ? "This word already has a fix in Dictionary" : ERRORS[code] || "Could not save");
        return;
      }
      closeDialog();
      toast("Fixed from your next dictation on");
    };
    for (const input of [phrase, replacement]) input.addEventListener("keydown", (e) => { if (e.key === "Enter") save(); });
    openDialog("Always fix a word", [
      el("label", { for: "fix-heard", text: "Heard as" }), phrase,
      el("label", { for: "fix-correct", text: "Should be" }), replacement,
    ], [
      el("button", { class: "btn btn-plain", text: "Cancel", "data-action": "cancel", onclick: closeDialog }),
      el("button", { class: "btn btn-dark", text: "Save", "data-action": "save", onclick: save }),
    ]);
    // With the misheard word already filled in, the cursor goes to the fix.
    if (heard) replacement.focus();
  }
  function closeMenu() {
    $("menu").hidden = true;
    menuId = null;
    for (const row of document.querySelectorAll(".row.menu-open")) row.classList.remove("menu-open");
  }
  async function deleteTranscript(id) {
    if (!(await confirmDialog("Delete this transcript?", "Delete"))) return;
    try {
      await invoke("history_delete", { id });
    } catch (err) {
      if (errorCode(err) !== "not_found") { toast("Could not delete"); return; }
    }
    for (const group of history.groups) group.rows = group.rows.filter((r) => r.id !== id);
    renderHistory();
    loadStats();
  }

  // ---- dictionary and snippets -------------------------------------------
  // The Mac's own microphone is named as the capture names it.
  const micLabel = (name) => (/^(MacBook|iMac|Mac|Studio Display).* Microphone$/.test(name) ? "Built-in mic (recommended)" : name);
  const entryLabel = (entry) => (entry.replacement ? `${entry.phrase} → ${entry.replacement}` : entry.phrase);

  async function loadList() {
    const seq = ++list.seq;
    const def = LISTS[list.page];
    const entries = await invoke("dictionary_list", { kind: def.kind, query: list.query || null, sort: list.sort });
    if (seq !== list.seq) return;
    $("list-rows").replaceChildren(...entries.map((entry) => el("button", {
      class: "entry", "data-id": entry.id, title: entryLabel(entry),
      // ✨ marks a word learned from the user's corrections.
      text: entry.learned ? `${entryLabel(entry)} ✨` : entryLabel(entry),
      onclick: () => entryDialog(entry),
    })));
    $("list-empty").hidden = entries.length > 0;
    $("list-empty").textContent = list.query ? "No results found" : def.empty;
  }
  function entryDialog(entry) {
    const def = LISTS[list.page];
    const snippet = def.kind === "snippet";
    const phrase = el("input", { type: "text", id: "entry-phrase", value: entry ? entry.phrase : "" });
    const replacement = snippet
      ? el("textarea", { id: "entry-replacement", rows: 5, value: entry ? entry.replacement || "" : "" })
      : el("input", { type: "text", id: "entry-replacement", value: entry ? entry.replacement || "" : "" });
    const body = [
      el("label", { for: "entry-phrase", text: snippet ? "When I say" : "Word or phrase" }), phrase,
      el("label", { for: "entry-replacement", text: snippet ? "Insert this text" : "Replace with (optional)" }), replacement,
    ];
    const save = async () => {
      try {
        await invoke("dictionary_save", {
          id: entry ? entry.id : null,
          phrase: phrase.value,
          replacement: replacement.value.trim() ? replacement.value : null,
          kind: def.kind,
        });
      } catch (err) {
        setDialogError(ERRORS[errorCode(err)] || "Could not save");
        return;
      }
      closeDialog();
      loadList();
    };
    const actions = [];
    if (entry) {
      actions.push(el("button", {
        class: "btn-link", text: "Delete", "data-action": "delete",
        onclick: async () => {
          if (!(await confirmDialog("Delete this entry?", "Delete"))) return;
          try { await invoke("dictionary_delete", { id: entry.id }); }
          catch (err) { if (errorCode(err) !== "not_found") { toast("Could not delete"); return; } }
          loadList();
        },
      }));
    }
    actions.push(
      el("button", { class: "btn btn-plain", text: "Cancel", "data-action": "cancel", onclick: closeDialog }),
      el("button", { class: "btn btn-dark", text: "Save", "data-action": "save", onclick: save }),
    );
    phrase.addEventListener("keydown", (e) => { if (e.key === "Enter") save(); });
    openDialog(entry ? def.edit : def.add, body, actions);
  }

  // ---- navigation --------------------------------------------------------
  function showPage(page) {
    for (const item of document.querySelectorAll("#sidebar .nav-item[data-page]")) {
      item.classList.toggle("active", item.dataset.page === page);
    }
    const isList = page !== "dictation";
    $("page-dictation").hidden = isList;
    $("page-list").hidden = !isList;
    if (!isList) return;
    list.page = page;
    list.query = "";
    list.sort = "recent";
    $("list-title").textContent = LISTS[page].title;
    $("list-search-input").value = "";
    $("list-search-input").hidden = true;
    $("list-sort").title = "Most recent first";
    loadList();
  }
  function showSection(section) {
    for (const item of document.querySelectorAll(".settings-nav .nav-item")) {
      item.classList.toggle("active", item.dataset.section === section);
    }
    $("settings-general").hidden = section !== "general";
    $("settings-system").hidden = section !== "system";
    $("settings-updates").hidden = section !== "updates";
  }
  function toggleSearch(input, onClear) {
    input.hidden = !input.hidden;
    if (!input.hidden) { input.focus(); return; }
    if (input.value) { input.value = ""; onClear(); }
  }

  // ---- wiring ------------------------------------------------------------
  for (const item of document.querySelectorAll("#sidebar .nav-item[data-page]")) {
    item.addEventListener("click", () => showPage(item.dataset.page));
  }
  $("toggle-sidebar").addEventListener("click", () => setSetting("sidebar_open", info.settings.sidebar_open === false));
  $("toggle-theme").addEventListener("click", () => setSetting("theme", effectiveTheme(info.settings.theme) === "dark" ? "light" : "dark"));
  $("open-permissions").addEventListener("click", () => invoke("open_permissions"));
  if ($("settings-fix-permissions")) $("settings-fix-permissions").addEventListener("click", () => invoke("open_permissions"));
  if ($("open-tutorial")) $("open-tutorial").addEventListener("click", () => invoke("open_onboarding"));
  if ($("start-tutorial-banner")) $("start-tutorial-banner").addEventListener("click", () => invoke("open_onboarding"));
  if ($("dismiss-tutorial-banner")) $("dismiss-tutorial-banner").addEventListener("click", () => { $("tutorial-banner").hidden = true; });

  const openAudioFolder = (id = null) =>
    invoke("open_audio_folder", { id }).catch(() => toast(id ? "Audio not available" : "Could not open audio folder"));

  $("history-audio-folder").addEventListener("click", () => openAudioFolder(null));
  $("history-search").addEventListener("click", () => {
    toggleSearch($("history-search-input"), () => { history.query = ""; loadHistory(true); });
    $("history-first-title").hidden = !$("history-search-input").hidden;
  });
  $("history-search-input").addEventListener("input", (e) => { history.query = e.target.value.trim(); loadHistory(true); });
  $("page-dictation").addEventListener("scroll", (e) => {
    const page = e.currentTarget;
    if (page.scrollTop + page.clientHeight >= page.scrollHeight - 300) loadHistory(false);
  });
  $("menu-fix").addEventListener("click", () => { const heard = menuSelection; closeMenu(); fixWordDialog(heard); });
  $("menu-audio").addEventListener("click", () => { const id = menuId; closeMenu(); if (id) openAudioFolder(id); });
  $("menu-delete").addEventListener("click", () => { const id = menuId; closeMenu(); if (id) deleteTranscript(id); });
  document.addEventListener("click", closeMenu);
  $("open-audio-folder").addEventListener("click", () => openAudioFolder(null));

  $("list-add").addEventListener("click", () => entryDialog(null));
  $("list-search").addEventListener("click", () => toggleSearch($("list-search-input"), () => { list.query = ""; loadList(); }));
  $("list-search-input").addEventListener("input", (e) => { list.query = e.target.value.trim(); loadList(); });
  $("list-sort").addEventListener("click", () => {
    list.sort = list.sort === "recent" ? "alpha" : "recent";
    $("list-sort").title = list.sort === "recent" ? "Most recent first" : "A to Z";
    loadList();
  });

  const openUpdatesTab = () => { showSection("updates"); $("settings").hidden = false; };
  $("open-settings").addEventListener("click", () => { showSection("general"); $("settings").hidden = false; });
  $("sidebar-update").addEventListener("click", openUpdatesTab);
  if ($("update-banner-btn")) $("update-banner-btn").addEventListener("click", openUpdatesTab);
  $("settings").addEventListener("click", (e) => { if (e.target === $("settings")) $("settings").hidden = true; });
  $("dialog").addEventListener("click", (e) => { if (e.target === $("dialog")) closeDialog(); });
  for (const item of document.querySelectorAll(".settings-nav .nav-item")) {
    item.addEventListener("click", () => showSection(item.dataset.section));
  }
  $("change-shortcut").addEventListener("click", async () => {
    const value = await chooseDialog("Push-to-talk key", PTT_KEYS, info.settings.ptt_key);
    if (value) setSetting("ptt_key", value);
  });
  $("change-activation").addEventListener("click", async () => {
    const value = await chooseDialog("Shortcut mode", ACTIVATIONS, info.settings.shortcut_activation || "push_to_talk");
    if (value) setSetting("shortcut_activation", value);
  });
  $("change-unload").addEventListener("click", async () => {
    const current = info.settings.model_unload_secs !== undefined ? String(info.settings.model_unload_secs) : "300";
    const value = await chooseDialog("Keep model in memory", UNLOAD_OPTIONS, current);
    if (value !== null) setSetting("model_unload_secs", Number(value));
  });
  $("change-microphone").addEventListener("click", async () => {
    let devices = { devices: [], default: null };
    try { devices = await invoke("devices_list"); } catch (err) { /* list stays empty */ }
    info.default_microphone = devices.default || info.default_microphone;
    const auto = devices.default ? `Auto-detect (${devices.default})` : "Auto-detect";
    const options = [["default", auto], ...devices.devices.map((name) => [name, micLabel(name)])];
    const value = await chooseDialog("Microphone", options, info.settings.microphone);
    if (value) setSetting("microphone", value);
  });
  $("change-language").addEventListener("click", async () => {
    const value = await chooseManyDialog("My languages", LANGUAGES, info.settings.languages || [], ANY_LANGUAGE);
    if (value) setSetting("languages", value);
  });
  $("theme-select").addEventListener("change", (e) => setSetting("theme", e.target.value));
  for (const sw of document.querySelectorAll(".switch[data-key]")) {
    sw.addEventListener("click", () => setSetting(sw.dataset.key, sw.getAttribute("aria-checked") !== "true"));
  }
  $("check-update").addEventListener("click", () => handleUpdateClick());

  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    if (!$("dialog").hidden) closeDialog();
    else if (!$("menu").hidden) closeMenu();
    else if (!$("settings").hidden) $("settings").hidden = true;
  });
  if (window.matchMedia) {
    window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => applySettings());
  }

  tauri.event.listen("dictation:saved", () => { loadHistory(true); loadStats(); });
  tauri.event.listen("session:notice", (e) => { if (e.payload && e.payload.message) toast(e.payload.message); });
  tauri.event.listen("settings:changed", () => loadSettings());
  tauri.event.listen("update:status", (e) => {
    if (!e.payload) return;
    updateState.status = e.payload;
    updateState.error = null;
    renderUpdate();
  });
  tauri.event.listen("open:updates", () => openUpdatesTab());

  window.flowlocalReady = Promise.all([loadSettings(), loadHistory(true), loadStats()]);
})();
