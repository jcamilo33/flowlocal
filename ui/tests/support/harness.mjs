// Loads a page of the app in jsdom with a fake Tauri bridge. The fake records
// every `invoke` and lets a test answer commands and emit backend events.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const src = (name) => fileURLToPath(new URL(`../../src/${name}`, import.meta.url));

export async function mount(page, handlers = {}) {
  const dom = new JSDOM(readFileSync(src(`${page}.html`), "utf8"), {
    runScripts: "outside-only",
    pretendToBeVisual: true,
  });
  const { window } = dom;
  const calls = [];
  const listeners = new Map();
  window.__TAURI__ = {
    core: {
      invoke: async (cmd, args) => {
        // Copied into this realm so `deepEqual` compares plain objects.
        calls.push({ cmd, args: JSON.parse(JSON.stringify(args ?? null)) });
        if (!(cmd in handlers)) throw new Error(`unexpected command: ${cmd}`);
        return handlers[cmd](args);
      },
    },
    event: {
      listen: async (name, fn) => {
        if (!listeners.has(name)) listeners.set(name, []);
        listeners.get(name).push(fn);
        return () => {};
      },
    },
  };
  for (const script of window.document.querySelectorAll("script[src]")) {
    window.eval(readFileSync(src(script.getAttribute("src")), "utf8"));
  }
  const flush = async () => {
    for (let i = 0; i < 6; i += 1) await new Promise((resolve) => setTimeout(resolve, 0));
  };
  await flush();

  const document = window.document;
  const $ = (selector) => document.querySelector(selector);
  const $$ = (selector) => [...document.querySelectorAll(selector)];
  return {
    window,
    document,
    calls,
    handlers,
    flush,
    $,
    $$,
    /** Calls of one command, in order. */
    callsOf: (cmd) => calls.filter((c) => c.cmd === cmd).map((c) => c.args),
    emit: async (name, payload) => {
      for (const fn of listeners.get(name) || []) fn({ event: name, payload });
      await flush();
    },
    click: async (target) => {
      const node = typeof target === "string" ? $(target) : target;
      if (!node) throw new Error(`nothing to click: ${target}`);
      node.dispatchEvent(new window.MouseEvent("click", { bubbles: true, cancelable: true }));
      await flush();
    },
    type: async (selector, value) => {
      const node = $(selector);
      node.value = value;
      node.dispatchEvent(new window.Event("input", { bubbles: true }));
      await flush();
    },
    choose: async (selector, value) => {
      const node = $(selector);
      node.value = value;
      node.dispatchEvent(new window.Event("change", { bubbles: true }));
      await flush();
    },
    key: async (key) => {
      document.dispatchEvent(new window.KeyboardEvent("keydown", { key, bubbles: true }));
      await flush();
    },
    /** Shown to the user: in the document and under no `hidden` ancestor. */
    visible: (target) => {
      const node = typeof target === "string" ? $(target) : target;
      return Boolean(node) && node.isConnected && !node.closest("[hidden]");
    },
  };
}

export const DEFAULT_SETTINGS = {
  ptt_key: "fn",
  shortcut_activation: "push_to_talk",
  microphone: "default",
  languages: ["pt"],
  theme: "light",
  launch_at_login: false,
  show_flow_bar: true,
  show_in_dock: true,
  sounds: true,
  mute_while_dictating: false,
  always_on_microphone: false,
  fuzzy_dictionary: true,
  model_unload_secs: 300,
  sidebar_open: true,
  onboarding_completed: false,
};

/** An in-memory stand-in for the Rust commands the hub calls. */
export function fakeBackend(overrides = {}) {
  const state = {
    settings: { ...DEFAULT_SETTINGS },
    permissions_ok: true,
    model_present: true,
    permissions: { accessibility: true, microphone: "granted", quarantined: false },
    secure_input: false,
    version: "0.1.0",
    devices: { devices: ["MacBook Pro Microphone", "AirPods"], default: "MacBook Pro Microphone" },
    stats: { total_words: 31991, total_words_label: "32.0K", wpm: 131, day_streak: 3, wait_label: "0.9s" },
    /** Newest first; each `{id, text, time_label, has_audio, day, title}`. */
    dictations: [],
    entries: [],
    nextId: 1,
    ...overrides,
  };
  const matches = (text, query) => !query || text.toLowerCase().includes(query.toLowerCase());
  const handlers = {
    settings_get: () => ({
      settings: { ...state.settings },
      version: state.version,
      permissions_ok: state.permissions_ok,
      secure_input: state.secure_input,
      missing_permissions: state.missing_permissions,
      default_microphone: state.devices.default,
      model_present: state.model_present,
    }),
    settings_set: ({ key, value }) => {
      state.settings[key] = value;
      return { ...state.settings };
    },
    devices_list: () => state.devices,
    open_permissions: () => null,
    permissions_status: () => ({
      accessibility: state.permissions.accessibility,
      microphone: state.permissions.microphone,
      permissions_ok: state.permissions.accessibility && state.permissions.microphone === "granted",
      quarantined: state.permissions.quarantined,
    }),
    request_microphone_permission: () => {
      if (state.permissions.microphone === "not_asked") state.permissions.microphone = "granted";
      return handlers.permissions_status();
    },
    request_accessibility_permission: () => {
      return handlers.permissions_status();
    },
    open_onboarding: () => null,
    complete_onboarding: ({ openHub }) => {
      state.settings.onboarding_completed = true;
      state.last_complete_open_hub = Boolean(openHub);
      return null;
    },
    open_audio_folder: () => null,
    update_cached: () => (state.latest_version && state.latest_version !== state.version ? { current: state.version, latest: state.latest_version, available: true, repo: "jcamilo33/flowlocal-releases" } : null),
    update_check: () => ({ current: state.version, latest: state.latest_version || state.version, available: Boolean(state.latest_version && state.latest_version !== state.version), repo: "jcamilo33/flowlocal-releases" }),
    update_install: () => state.latest_version || state.version,
    stats_get: () => ({ ...state.stats }),
    history_list: ({ query, before, limit }) => {
      const all = state.dictations.filter((d) => matches(d.text, query));
      const start = before ? all.findIndex((d) => d.id === before.id) + 1 : 0;
      const page = all.slice(start, start + limit);
      const groups = [];
      for (const d of page) {
        let group = groups[groups.length - 1];
        if (!group || group.day !== d.day) {
          group = { day: d.day, title: d.title, rows: [] };
          groups.push(group);
        }
        group.rows.push({ id: d.id, text: d.text, time_label: d.time_label, has_audio: d.has_audio, created_at: d.created_at });
      }
      const last = page[page.length - 1];
      const more = start + limit < all.length;
      return { groups, next: more ? { created_at: last.created_at, id: last.id } : null };
    },
    history_copy: () => null,
    history_play: () => null,
    history_delete: ({ id }) => {
      state.dictations = state.dictations.filter((d) => d.id !== id);
      return null;
    },
    dictionary_list: ({ kind, query, sort }) => {
      const rows = state.entries
        .filter((e) => e.is_snippet === (kind === "snippet"))
        .filter((e) => matches(e.phrase, query) || matches(e.replacement || "", query));
      rows.sort((a, b) => (sort === "alpha" ? a.phrase.toLowerCase().localeCompare(b.phrase.toLowerCase()) : b.created_at - a.created_at));
      return rows.map((e) => ({ ...e }));
    },
    dictionary_save: ({ id, phrase, replacement, kind }) => {
      const clean = (phrase || "").trim();
      if (!clean) throw "empty_phrase";
      if (state.entries.some((e) => e.id !== id && e.phrase.toLowerCase() === clean.toLowerCase())) throw "duplicate_phrase";
      if (kind === "snippet" && !replacement) throw "empty_replacement";
      const existing = state.entries.find((e) => e.id === id);
      if (existing) {
        Object.assign(existing, { phrase: clean, replacement });
        return { ...existing };
      }
      const entry = { id: `e${state.nextId}`, phrase: clean, replacement, is_snippet: kind === "snippet", uses: 0, created_at: 1000 + state.nextId };
      state.nextId += 1;
      state.entries.push(entry);
      return { ...entry };
    },
    dictionary_delete: ({ id }) => {
      state.entries = state.entries.filter((e) => e.id !== id);
      return null;
    },
  };
  return { state, handlers };
}

export function dictation(n, extra = {}) {
  return {
    id: `d${n}`,
    text: `ditado número ${n}`,
    time_label: "9:47am",
    has_audio: false,
    day: "2026-11-11",
    title: "TODAY",
    created_at: 2_000_000 - n,
    ...extra,
  };
}
