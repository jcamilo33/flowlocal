"use strict";
// Flow Bar window: draws the session state it is told about and forwards the
// three button clicks. It never decides a transition itself.
(() => {
  const tauri = window.__TAURI__;
  const $ = (id) => document.getElementById(id);
  const BARS = 10;
  // Middle bars move more than the edges, like a spoken envelope.
  const SHAPE = [0.35, 0.55, 0.8, 1, 0.7, 0.9, 1, 0.75, 0.5, 0.3];
  const MAX_BAR = 18;
  const MIN_BAR = 2;

  let state = "idle";
  let showWhenIdle = true;
  let noticeText = "";
  let noticeTimer = null;

  for (let i = 0; i < BARS; i += 1) $("wave").append(document.createElement("i"));

  const capturing = () => state === "recording" || state === "locked";

  function setLevel(level) {
    const value = Math.max(0, Math.min(1, Number(level) || 0));
    [...$("wave").children].forEach((bar, i) => {
      bar.style.height = `${Math.round(MIN_BAR + value * SHAPE[i] * (MAX_BAR - MIN_BAR))}px`;
    });
  }

  function render() {
    const bar = $("bar");
    const cancelled = state === "cancelled";
    const hasNotice = Boolean(noticeText) && !capturing() && !cancelled;
    bar.dataset.state = cancelled ? "idle" : state;
    bar.classList.toggle("gone", cancelled || hasNotice || (state === "idle" && !showWhenIdle));
    $("wave").hidden = !capturing();
    $("processing").hidden = state !== "processing";
    $("cancel").hidden = state !== "locked";
    $("confirm").hidden = state !== "locked";
    $("cancelled").hidden = !cancelled;
    $("error-notice").hidden = !hasNotice;
    $("error-text").textContent = noticeText;
    if (!capturing()) setLevel(0);
  }

  function apply(payload) {
    if (!payload) return;
    if (typeof payload.state === "string") state = payload.state;
    if (capturing()) {
      clearTimeout(noticeTimer);
      noticeText = "";
    }
    render();
    if (payload.level !== undefined && capturing()) setLevel(payload.level);
  }

  function showNotice(payload) {
    if (!payload || !payload.message) return;
    noticeText = payload.message;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => {
      noticeText = "";
      render();
    }, 4000);
    render();
  }

  const act = (action) => tauri.core.invoke("session_action", { action });
  $("cancel").addEventListener("click", () => act("cancel"));
  $("confirm").addEventListener("click", () => act("confirm"));
  $("undo").addEventListener("click", () => act("undo"));

  async function loadSettings() {
    const info = await tauri.core.invoke("settings_get");
    showWhenIdle = info.settings.show_flow_bar !== false;
    render();
  }

  tauri.event.listen("session:state", (event) => apply(event.payload));
  tauri.event.listen("session:level", (event) => { if (capturing()) setLevel(event.payload); });
  tauri.event.listen("session:notice", (event) => showNotice(event.payload));
  tauri.event.listen("settings:changed", () => loadSettings());

  render();
  window.flowbarReady = loadSettings();
})();
