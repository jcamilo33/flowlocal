import { test } from "node:test";
import assert from "node:assert/strict";
import { mount, fakeBackend, dictation } from "./support/harness.mjs";

async function hub(overrides) {
  const backend = fakeBackend(overrides);
  const ui = await mount("index", backend.handlers);
  return { ui, state: backend.state };
}
const rowIds = (ui) => ui.$$("#history-list .row").map((r) => r.dataset.id);
const entryTexts = (ui) => ui.$$("#list-rows .entry").map((r) => r.textContent);
const dialogButton = (ui, action) => ui.$(`#dialog [data-action="${action}"]`);

test("permission notice", async () => {
  const { ui } = await hub({ permissions_ok: false });
  assert.equal(ui.visible("#permission-notice"), true);
  assert.equal(ui.$("#permission-notice span").textContent, "FlowLocal needs Accessibility and Microphone access");
  assert.equal(ui.$("#open-permissions").textContent, "Open System Settings");
  assert.equal(ui.callsOf("open_permissions").length, 0);
  await ui.click("#open-permissions");
  assert.equal(ui.callsOf("open_permissions").length, 1);

  const granted = await hub({ permissions_ok: true });
  assert.equal(granted.ui.visible("#permission-notice"), false);
});

test("permission notice names what is missing", async () => {
  const text = async (missing) => (await hub({ permissions_ok: false, missing_permissions: missing })).ui.$("#permission-notice span").textContent;
  assert.equal(await text(["accessibility"]), "FlowLocal needs Accessibility access");
  assert.equal(await text(["microphone"]), "FlowLocal needs Microphone access");
  assert.equal(await text(["accessibility", "microphone"]), "FlowLocal needs Accessibility and Microphone access");
});

test("closed sidebar leaves the panel in the wide column", async () => {
  const css = (await import("node:fs")).readFileSync(new URL("../src/styles.css", import.meta.url), "utf8");
  assert.match(css, /body\.sidebar-closed \{ grid-template-columns: 0px minmax\(0, 1fr\); \}/, "two tracks, so the fold animates");
  assert.match(css, /#panel \{ grid-column: 2;/, "the panel stays in the wide column");
  assert.match(css, /#sidebar \{ grid-column: 1;/);
});

test("history search", async () => {
  const { ui } = await hub({
    dictations: [
      dictation(1, { text: "Paper Design está rodando" }),
      dictation(2, { text: "Não utilize Artifacts" }),
      dictation(3, { text: "leve para o paper" }),
    ],
  });
  assert.deepEqual(rowIds(ui), ["d1", "d2", "d3"]);
  assert.equal(ui.visible("#history-search-input"), false);
  await ui.click("#history-search");
  assert.equal(ui.visible("#history-search-input"), true);

  await ui.type("#history-search-input", "PAPER");
  assert.equal(ui.callsOf("history_list").at(-1).query, "PAPER");
  assert.deepEqual(rowIds(ui), ["d1", "d3"]);
  assert.equal(ui.visible("#history-empty"), false);

  await ui.type("#history-search-input", "zebra");
  assert.deepEqual(rowIds(ui), []);
  assert.equal(ui.visible("#history-empty"), true);
  assert.equal(ui.$("#history-empty").textContent, "No results found");
});

test("history loads next page", async () => {
  const dictations = Array.from({ length: 60 }, (_, i) => dictation(i + 1));
  const { ui } = await hub({ dictations });
  assert.equal(rowIds(ui).length, 50);
  assert.deepEqual(ui.callsOf("history_list"), [{ query: null, before: null, limit: 50 }]);

  ui.$("#page-dictation").dispatchEvent(new ui.window.Event("scroll"));
  await ui.flush();
  const second = ui.callsOf("history_list")[1];
  assert.deepEqual(second, { query: null, before: { created_at: dictations[49].created_at, id: "d50" }, limit: 50 });
  assert.deepEqual(rowIds(ui), dictations.map((d) => d.id), "the next page is appended after the first");

  ui.$("#page-dictation").dispatchEvent(new ui.window.Event("scroll"));
  await ui.flush();
  assert.equal(ui.callsOf("history_list").length, 2, "nothing more is asked once the last page arrived");
});

test("history copy", async () => {
  const { ui } = await hub({ dictations: [dictation(1), dictation(2)] });
  assert.equal(ui.visible("#toast"), false);
  await ui.click('.row[data-id="d2"] [data-action="copy"]');
  assert.deepEqual(ui.callsOf("history_copy"), [{ id: "d2" }]);
  assert.equal(ui.visible("#toast"), true);
  assert.equal(ui.$("#toast-text").textContent, "Transcript copied");
});

test("history play", async () => {
  const { ui } = await hub({ dictations: [dictation(1, { has_audio: true }), dictation(2, { has_audio: false })] });
  assert.ok(ui.$('.row[data-id="d1"] [data-action="play"]'), "a row with audio has the play button");
  assert.equal(ui.$('.row[data-id="d2"] [data-action="play"]'), null, "a row without audio has none");
  await ui.click('.row[data-id="d1"] [data-action="play"]');
  assert.deepEqual(ui.callsOf("history_play"), [{ id: "d1" }]);
});

test("history fix a word", async () => {
  const { ui, state } = await hub({ dictations: [dictation(1, { text: "Subir no Hercnys hoje" }), dictation(2)] });

  // select the misheard word in the row, then open its menu
  const textNode = ui.$('.row[data-id="d1"] .row-text').firstChild;
  const range = ui.document.createRange();
  range.setStart(textNode, 9);
  range.setEnd(textNode, 16);
  ui.window.getSelection().removeAllRanges();
  ui.window.getSelection().addRange(range);
  await ui.click('.row[data-id="d1"] [data-action="more"]');
  assert.equal(ui.$("#menu-fix").textContent, "Always fix a word…");
  await ui.click("#menu-fix");
  assert.equal(ui.visible("#menu"), false);
  assert.equal(ui.$("#dialog-title").textContent, "Always fix a word");
  assert.equal(ui.$("#fix-heard").value, "Hercnys", "the selection is the misheard word");

  await ui.click(dialogButton(ui, "save"));
  assert.equal(ui.$("#dialog-error").textContent, "Enter how it should be written");
  assert.equal(ui.callsOf("dictionary_save").length, 0);

  await ui.type("#fix-correct", " Hetzner ");
  await ui.click(dialogButton(ui, "save"));
  assert.deepEqual(ui.callsOf("dictionary_save"), [{ id: null, phrase: "Hercnys", replacement: "Hetzner", kind: "word" }]);
  assert.equal(ui.visible("#dialog"), false);
  assert.deepEqual(state.entries.map((e) => [e.phrase, e.replacement]).at(-1), ["Hercnys", "Hetzner"]);

  // no selection in this row: the field starts empty; a second fix for the same word is refused
  ui.window.getSelection().removeAllRanges();
  await ui.click('.row[data-id="d2"] [data-action="more"]');
  await ui.click("#menu-fix");
  assert.equal(ui.$("#fix-heard").value, "");
  await ui.type("#fix-heard", "hercnys");
  await ui.type("#fix-correct", "Hetzner");
  await ui.click(dialogButton(ui, "save"));
  assert.equal(ui.$("#dialog-error").textContent, "This word already has a fix in Dictionary");
});

test("history delete", async () => {
  const { ui, state } = await hub({ dictations: [dictation(1), dictation(2), dictation(3)] });
  await ui.click('.row[data-id="d2"] [data-action="more"]');
  assert.equal(ui.visible("#menu"), true);
  assert.equal(ui.$("#menu-delete").textContent, "Delete");
  await ui.click("#menu-delete");
  assert.equal(ui.visible("#dialog"), true);
  assert.equal(ui.$("#dialog-title").textContent, "Delete this transcript?");

  await ui.click(dialogButton(ui, "cancel"));
  assert.equal(ui.visible("#dialog"), false);
  assert.equal(ui.callsOf("history_delete").length, 0, "cancelling deletes nothing");
  assert.deepEqual(rowIds(ui), ["d1", "d2", "d3"]);

  await ui.click('.row[data-id="d2"] [data-action="more"]');
  await ui.click("#menu-delete");
  assert.equal(ui.$("#stat-words").textContent, "32.0K");
  state.stats = { total_words: 31000, total_words_label: "31.0K", wpm: 120, day_streak: 2 };
  await ui.click(dialogButton(ui, "confirm"));
  assert.equal(ui.$("#stat-words").textContent, "31.0K", "the stats are read again after a delete");
  assert.equal(ui.$("#stat-wpm").textContent, "120");
  assert.equal(ui.$("#stat-streak").textContent, "2");
  assert.deepEqual(ui.callsOf("history_delete"), [{ id: "d2" }]);
  assert.deepEqual(rowIds(ui), ["d1", "d3"]);
  assert.equal(ui.visible("#dialog"), false);
});

test("history empty state", async () => {
  const { ui } = await hub({ dictations: [] });
  assert.equal(rowIds(ui).length, 0);
  assert.equal(ui.visible("#history-empty"), true);
  assert.equal(ui.$("#history-empty").textContent, "Hold fn and speak to dictate anywhere.");

  const filled = await hub({ dictations: [dictation(1)] });
  assert.equal(filled.ui.visible("#history-empty"), false);
});

test("history live update", async () => {
  const { ui, state } = await hub({ dictations: [dictation(1), dictation(2)] });
  assert.equal(ui.$("#stat-words").textContent, "32.0K");
  assert.equal(ui.$("#stat-wpm").textContent, "131");
  assert.equal(ui.$("#stat-streak").textContent, "3");
  assert.equal(ui.$("#stat-wait").textContent, "0.9s");

  state.dictations.unshift(dictation(0, { id: "novo", text: "ditado que acabou de chegar" }));
  state.stats = { total_words: 32500, total_words_label: "32.5K", wpm: 140, day_streak: 4 };
  await ui.emit("dictation:saved", { id: "novo" });

  assert.deepEqual(rowIds(ui), ["novo", "d1", "d2"]);
  assert.equal(ui.$('.row[data-id="novo"] .row-text').textContent, "ditado que acabou de chegar");
  assert.equal(ui.$("#stat-words").textContent, "32.5K");
  assert.equal(ui.$("#stat-wpm").textContent, "140");
  assert.equal(ui.$("#stat-streak").textContent, "4");
});

const WORDS = [
  { id: "w1", phrase: "Wispr Flow", replacement: null, is_snippet: false, uses: 1, created_at: 10 },
  { id: "w2", phrase: "btw", replacement: "by the way", is_snippet: false, uses: 0, created_at: 30 },
  { id: "w3", phrase: "Marina", replacement: null, is_snippet: false, uses: 0, created_at: 20 },
  { id: "s1", phrase: "my email address", replacement: "a@b.com", is_snippet: true, uses: 3, created_at: 40 },
];
const words = () => WORDS.map((w) => ({ ...w }));

test("dictionary add", async () => {
  const { ui, state } = await hub({ entries: words() });
  await ui.click('.nav-item[data-page="dictionary"]');
  assert.equal(ui.$("#list-title").textContent, "Dictionary");
  assert.equal(ui.visible("#dialog"), false);
  await ui.click("#list-add");
  assert.equal(ui.visible("#dialog"), true);
  assert.equal(ui.visible("#entry-phrase"), true);

  await ui.click(dialogButton(ui, "save"));
  assert.equal(ui.visible("#dialog-error"), true);
  assert.equal(ui.$("#dialog-error").textContent, "Enter a word or phrase");

  ui.$("#entry-phrase").value = "wispr flow";
  await ui.click(dialogButton(ui, "save"));
  assert.equal(ui.$("#dialog-error").textContent, "This entry already exists");
  assert.equal(state.entries.length, 4, "a rejected save creates nothing");

  ui.$("#entry-phrase").value = "Ghostty";
  await ui.click(dialogButton(ui, "save"));
  assert.equal(ui.visible("#dialog"), false);
  assert.deepEqual(ui.callsOf("dictionary_save").at(-1), { id: null, phrase: "Ghostty", replacement: null, kind: "word" });
  assert.deepEqual(entryTexts(ui), ["Ghostty", "btw → by the way", "Marina", "Wispr Flow"]);

  await ui.click('.nav-item[data-page="snippets"]');
  assert.equal(ui.$("#list-title").textContent, "Snippets");
  await ui.click("#list-add");
  ui.$("#entry-phrase").value = "assinatura";
  await ui.click(dialogButton(ui, "save"));
  assert.equal(ui.$("#dialog-error").textContent, "Enter the text to insert");
  ui.$("#entry-replacement").value = "Abraço, J.";
  await ui.click(dialogButton(ui, "save"));
  assert.deepEqual(ui.callsOf("dictionary_save").at(-1), { id: null, phrase: "assinatura", replacement: "Abraço, J.", kind: "snippet" });
  assert.deepEqual(entryTexts(ui), ["assinatura → Abraço, J.", "my email address → a@b.com"]);
});

test("dictionary edit and delete", async () => {
  const { ui } = await hub({ entries: words() });
  await ui.click('.nav-item[data-page="dictionary"]');
  await ui.click('.entry[data-id="w2"]');
  assert.equal(ui.visible("#dialog"), true);
  assert.equal(ui.$("#entry-phrase").value, "btw");
  assert.equal(ui.$("#entry-replacement").value, "by the way");

  ui.$("#entry-replacement").value = "a propósito";
  await ui.click(dialogButton(ui, "save"));
  assert.deepEqual(ui.callsOf("dictionary_save"), [{ id: "w2", phrase: "btw", replacement: "a propósito", kind: "word" }]);
  assert.equal(ui.$('.entry[data-id="w2"]').textContent, "btw → a propósito");

  await ui.click('.entry[data-id="w3"]');
  await ui.click(dialogButton(ui, "delete"));
  assert.equal(ui.$("#dialog-title").textContent, "Delete this entry?");
  await ui.click(dialogButton(ui, "cancel"));
  assert.equal(ui.callsOf("dictionary_delete").length, 0);
  assert.ok(ui.$('.entry[data-id="w3"]'), "cancelling keeps the entry");

  await ui.click('.entry[data-id="w3"]');
  await ui.click(dialogButton(ui, "delete"));
  await ui.click(dialogButton(ui, "confirm"));
  assert.deepEqual(ui.callsOf("dictionary_delete"), [{ id: "w3" }]);
  assert.equal(ui.$('.entry[data-id="w3"]'), null);
  assert.deepEqual(entryTexts(ui), ["btw → a propósito", "Wispr Flow"]);
});

test("dictionary search sort empty", async () => {
  const { ui } = await hub({ entries: words() });
  await ui.click('.nav-item[data-page="dictionary"]');
  assert.deepEqual(ui.callsOf("dictionary_list").at(-1), { kind: "word", query: null, sort: "recent" });
  assert.deepEqual(entryTexts(ui), ["btw → by the way", "Marina", "Wispr Flow"]);

  await ui.click("#list-sort");
  assert.equal(ui.callsOf("dictionary_list").at(-1).sort, "alpha");
  assert.deepEqual(entryTexts(ui), ["btw → by the way", "Marina", "Wispr Flow"].sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase())));
  await ui.click("#list-sort");
  assert.equal(ui.callsOf("dictionary_list").at(-1).sort, "recent");

  assert.equal(ui.visible("#list-search-input"), false);
  await ui.click("#list-search");
  assert.equal(ui.visible("#list-search-input"), true);
  await ui.type("#list-search-input", "WAY");
  assert.equal(ui.callsOf("dictionary_list").at(-1).query, "WAY");
  assert.deepEqual(entryTexts(ui), ["btw → by the way"]);

  const empty = await hub({ entries: [] });
  await empty.ui.click('.nav-item[data-page="dictionary"]');
  assert.equal(empty.ui.visible("#list-empty"), true);
  assert.equal(empty.ui.$("#list-empty").textContent, "No words yet");
  await empty.ui.click('.nav-item[data-page="snippets"]');
  assert.equal(empty.ui.$("#list-empty").textContent, "No snippets yet");
  assert.equal(ui.visible("#list-empty"), false);
});

test("dictionary learned mark", async () => {
  const learned = { id: "w9", phrase: "coder-notes", replacement: null, is_snippet: false, uses: 1, created_at: 9_000_000_000_000, learned: true };
  const { ui } = await hub({ entries: [...words(), learned] });
  await ui.click('.nav-item[data-page="dictionary"]');
  const texts = entryTexts(ui);
  assert.equal(texts[0], "coder-notes ✨", "a learned word carries the mark");
  assert.equal(texts.filter((t) => t.includes("✨")).length, 1, "and only that one");
  assert.equal(ui.$('.entry[data-id="w9"]').title, "coder-notes");
});

test("settings", async () => {
  const { ui, state } = await hub();
  const lastSet = () => ui.callsOf("settings_set").at(-1);

  // open, close with Esc, close by clicking outside
  assert.equal(ui.visible("#settings"), false);
  await ui.click("#open-settings");
  assert.equal(ui.visible("#settings"), true);
  assert.equal(ui.visible("#settings-general"), true);
  await ui.key("Escape");
  assert.equal(ui.visible("#settings"), false, "Esc closes the dialog");
  await ui.click("#open-settings");
  await ui.click(".settings-dialog");
  assert.equal(ui.visible("#settings"), true, "a click inside keeps it open");
  await ui.click("#settings");
  assert.equal(ui.visible("#settings"), false, "a click outside closes it");
  await ui.click("#open-settings");
  assert.equal(ui.$("#app-version").textContent, "FlowLocal v0.1.0");

  // the three Change buttons
  assert.equal(ui.$("#shortcut-text").textContent, "Hold fn and speak.");
  await ui.click("#change-shortcut");
  await ui.click('#dialog .option[data-value="right_option"]');
  assert.deepEqual(lastSet(), { key: "ptt_key", value: "right_option" });
  assert.equal(ui.$("#shortcut-text").textContent, "Hold Right Option and speak.");

  assert.equal(ui.$("#microphone-text").textContent, "Auto-detect (MacBook Pro Microphone)");
  await ui.click("#change-microphone");
  await ui.click('#dialog .option[data-value="AirPods"]');
  assert.deepEqual(lastSet(), { key: "microphone", value: "AirPods" });
  assert.equal(ui.$("#microphone-text").textContent, "AirPods");
  await ui.click("#change-microphone");
  assert.equal(ui.$('#dialog .option[data-value="MacBook Pro Microphone"]').textContent.trim(), "Built-in mic (recommended)");
  await ui.click('#dialog .option[data-value="MacBook Pro Microphone"]');
  assert.deepEqual(lastSet(), { key: "microphone", value: "MacBook Pro Microphone" });
  assert.equal(ui.$("#microphone-text").textContent, "Built-in mic (recommended)");

  assert.equal(ui.$("#language-text").textContent, "Portuguese");
  await ui.click("#change-language");
  assert.equal(ui.$('#dialog .option[data-value="pt"]').getAttribute("aria-checked"), "true");
  await ui.click('#dialog .option[data-value="es"]');
  await ui.click('#dialog .option[data-value="en"]');
  await ui.click('#dialog [data-action="save"]');
  assert.deepEqual(lastSet(), { key: "languages", value: ["pt", "en", "es"] }, "in list order, not click order");
  assert.equal(ui.$("#language-text").textContent, "Portuguese, English, Spanish");

  await ui.click("#change-language");
  await ui.click('#dialog .option[data-value="pt"]');
  await ui.click('#dialog [data-action="cancel"]');
  assert.deepEqual(lastSet(), { key: "languages", value: ["pt", "en", "es"] }, "Cancel saves nothing");

  await ui.click("#change-language");
  await ui.click('#dialog .option[data-value=""]');
  assert.equal(ui.$('#dialog .option[data-value="en"]').getAttribute("aria-checked"), "false", "any language clears the picks");
  await ui.click('#dialog [data-action="save"]');
  assert.deepEqual(lastSet(), { key: "languages", value: [] });
  assert.equal(ui.$("#language-text").textContent, "Any language (auto-detect)");
  assert.equal(ui.visible("#settings"), true, "choosing a value leaves Settings open");

  // theme: the select and the moon icon
  const root = ui.document.documentElement;
  assert.equal(root.dataset.theme, "light");
  await ui.choose("#theme-select", "dark");
  assert.deepEqual(lastSet(), { key: "theme", value: "dark" });
  assert.equal(root.dataset.theme, "dark");
  await ui.click("#toggle-theme");
  assert.deepEqual(lastSet(), { key: "theme", value: "light" });
  assert.equal(root.dataset.theme, "light");
  assert.equal(ui.$("#theme-select").value, "light");
  await ui.click("#toggle-theme");
  assert.equal(root.dataset.theme, "dark");
  assert.equal(state.settings.theme, "dark");

  // the five System switches
  await ui.click('.settings-nav [data-section="system"]');
  assert.equal(ui.visible("#settings-system"), true);
  assert.equal(ui.visible("#settings-general"), false);
  const switches = ui.$$("#settings-system .switch");
  assert.deepEqual(
    switches.map((s) => s.dataset.key),
    ["launch_at_login", "show_flow_bar", "show_in_dock", "sounds", "mute_while_dictating", "always_on_microphone", "fuzzy_dictionary"],
  );
  for (const sw of switches) {
    const key = sw.dataset.key;
    const before = state.settings[key];
    assert.equal(sw.getAttribute("aria-checked"), String(before), `${key} shows its stored value`);
    await ui.click(sw);
    assert.deepEqual(lastSet(), { key, value: !before });
    assert.equal(sw.getAttribute("aria-checked"), String(!before));
    assert.equal(state.settings[key], !before);
  }

  // the collapse icon hides and shows the sidebar
  await ui.key("Escape");
  const body = ui.document.body;
  assert.equal(body.classList.contains("sidebar-closed"), false);
  await ui.click("#toggle-sidebar");
  assert.deepEqual(lastSet(), { key: "sidebar_open", value: false });
  assert.equal(body.classList.contains("sidebar-closed"), true);
  await ui.click("#toggle-sidebar");
  assert.deepEqual(lastSet(), { key: "sidebar_open", value: true });
  assert.equal(body.classList.contains("sidebar-closed"), false);
});

test("secure input notice and advanced settings", async () => {
  const sec = await hub({ secure_input: true });
  assert.equal(sec.ui.visible("#secure-input-notice"), true);

  const { ui } = await hub();
  assert.equal(ui.visible("#secure-input-notice"), false);
  await ui.click("#open-settings");

  await ui.click("#change-activation");
  await ui.click('#dialog .option[data-value="hold_or_toggle"]');
  assert.deepEqual(ui.callsOf("settings_set").at(-1), { key: "shortcut_activation", value: "hold_or_toggle" });
  assert.equal(ui.$("#shortcut-text").textContent, "Hold or tap fn to speak.");

  await ui.click('.settings-nav .nav-item[data-section="system"]');
  await ui.click("#change-unload");
  await ui.click('#dialog .option[data-value="0"]');
  assert.deepEqual(ui.callsOf("settings_set").at(-1), { key: "model_unload_secs", value: 0 });
  assert.equal(ui.$("#unload-text").textContent, "Always (faster startup)");

  await ui.click('.switch[data-key="always_on_microphone"]');
  assert.deepEqual(ui.callsOf("settings_set").at(-1), { key: "always_on_microphone", value: true });
});

test("github update tab, sidebar badge, and tray event", async () => {
  const upToDate = await hub();
  assert.equal(upToDate.ui.visible("#sidebar-update"), false, "hidden when no update is available");
  await upToDate.ui.click("#open-settings");
  assert.equal(upToDate.ui.visible("#settings-updates"), false);
  await upToDate.ui.click('.settings-nav .nav-item[data-section="updates"]');
  assert.equal(upToDate.ui.visible("#settings-updates"), true);
  assert.equal(upToDate.ui.visible("#settings-system"), false, "updates lives outside system");
  assert.equal(upToDate.ui.$("#update-text").textContent, "Current version v0.1.0 · GitHub Releases");
  await upToDate.ui.click("#check-update");
  assert.equal(upToDate.ui.callsOf("update_check").length, 1);
  assert.equal(upToDate.ui.$("#update-text").textContent, "Up to date (v0.1.0)");

  // When a new release is detected in background, sidebar badge above Settings and Dictation banner show up
  await upToDate.ui.emit("update:status", { current: "0.1.0", latest: "0.1.5", available: true, repo: "jcamilo33/flowlocal-releases" });
  assert.equal(upToDate.ui.visible("#sidebar-update"), true);
  assert.equal(upToDate.ui.visible("#update-banner"), true);
  assert.equal(upToDate.ui.$("#update-banner-text").textContent, "FlowLocal v0.1.5 is available");
  assert.equal(upToDate.ui.$("#sidebar-update-text").textContent, "Update v0.1.5");
  await upToDate.ui.key("Escape");
  assert.equal(upToDate.ui.visible("#settings"), false);
  await upToDate.ui.click("#sidebar-update");
  assert.equal(upToDate.ui.visible("#settings"), true);
  assert.equal(upToDate.ui.visible("#settings-updates"), true);
  assert.equal(upToDate.ui.$("#check-update").textContent, "Update to v0.1.5");

  // Tray menu event opens Settings directly on Updates
  await upToDate.ui.key("Escape");
  await upToDate.ui.emit("open:updates");
  assert.equal(upToDate.ui.visible("#settings"), true);
  assert.equal(upToDate.ui.visible("#settings-updates"), true);

  const newer = await hub({ latest_version: "0.1.5" });
  assert.equal(newer.ui.visible("#sidebar-update"), true);
  await newer.ui.click("#sidebar-update");
  await newer.ui.click("#check-update");
  assert.equal(newer.ui.callsOf("update_install").length, 1);
  assert.equal(newer.ui.$("#toast-text").textContent, "Updating to v0.1.5…");
});

test("open recorded audio folder in Finder", async () => {
  const { ui } = await hub({ dictations: [dictation(1, { has_audio: true }), dictation(2, { has_audio: false })] });

  await ui.click("#history-audio-folder");
  assert.deepEqual(ui.callsOf("open_audio_folder").at(-1), { id: null });

  await ui.click('.row[data-id="d2"] [data-action="more"]');
  assert.equal(ui.visible("#menu-audio"), false, "hidden when recording has no audio");

  await ui.click('.row[data-id="d1"] [data-action="more"]');
  assert.equal(ui.visible("#menu-audio"), true, "shown when recording has audio");
  assert.equal(ui.$("#menu-audio").textContent, "Show audio in Finder");
  await ui.click("#menu-audio");
  assert.deepEqual(ui.callsOf("open_audio_folder").at(-1), { id: "d1" });

  await ui.click("#open-settings");
  await ui.click('.settings-nav .nav-item[data-section="system"]');
  await ui.click("#open-audio-folder");
  assert.deepEqual(ui.callsOf("open_audio_folder").at(-1), { id: null });
});

test("tutorial launch banner and settings health notice", async () => {
  const { ui } = await hub({ permissions_ok: false, missing_permissions: ["accessibility"] });
  assert.equal(ui.visible("#tutorial-banner"), true);
  await ui.click("#start-tutorial-banner");
  assert.equal(ui.callsOf("open_onboarding").length, 1);

  await ui.click("#dismiss-tutorial-banner");
  assert.equal(ui.visible("#tutorial-banner"), false);

  await ui.click("#open-settings");
  assert.equal(ui.visible("#settings-health-notice"), true);
  assert.equal(ui.$("#settings-health-title").textContent, "FlowLocal needs Accessibility access");
  await ui.click("#settings-fix-permissions");
  assert.equal(ui.callsOf("open_permissions").length, 1);

  await ui.click("#open-tutorial");
  assert.equal(ui.callsOf("open_onboarding").length, 2);

  const missingModel = await hub({ permissions_ok: true, model_present: false });
  await missingModel.ui.click("#open-settings");
  assert.equal(missingModel.ui.visible("#settings-health-notice"), true);
  assert.equal(missingModel.ui.$("#settings-health-title").textContent, "Speech model missing");
});
