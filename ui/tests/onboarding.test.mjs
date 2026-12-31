import { test } from "node:test";
import assert from "node:assert/strict";
import { mount, fakeBackend } from "./support/harness.mjs";

async function onboarding(overrides = {}) {
  const backend = fakeBackend({
    permissions: { accessibility: false, microphone: "not_asked", quarantined: false },
    ...overrides,
  });
  const ui = await mount("onboarding", backend.handlers);
  return { ui, state: backend.state };
}

test("welcome bloom enters interactive steps, saves settings, and completes onboarding", async () => {
  const { ui, state } = await onboarding();

  assert.equal(ui.visible("#welcome-layer"), true);
  assert.equal(ui.callsOf("settings_get").length, 1);

  // Enter tutorial from Welcome CTA
  await ui.click("#welcome-cta");
  assert.equal(ui.$("#welcome-layer").classList.contains("exiting"), true);
  assert.equal(ui.visible("#split-layout"), true);
  assert.equal(ui.visible("#completion-view"), false);

  // Step 2: Activation Mode & Languages persist to FlowLocal settings
  await ui.click('#step-rail [data-step="1"]');
  await ui.click('.mode-card[data-mode="hold_or_toggle"]');
  assert.deepEqual(ui.callsOf("settings_set").at(-1), { key: "shortcut_activation", value: "hold_or_toggle" });
  assert.equal(state.settings.shortcut_activation, "hold_or_toggle");

  await ui.click('.lang-pill[data-lang="es"]');
  assert.deepEqual(ui.callsOf("settings_set").at(-1), { key: "languages", value: ["pt", "es"] });

  // Step 3: Smart rewrite + Finder preview
  await ui.click("#btn-continue");
  await ui.click("#btn-smart-rewrite");
  await ui.click("#btn-finder-preview");
  assert.equal(ui.$('[data-challenge="test_dict"]').classList.contains("done"), true);
  assert.equal(ui.$('[data-challenge="test_finder"]').classList.contains("done"), true);

  // Step 4: Live OS Permissions
  await ui.click("#btn-continue");
  assert.equal(ui.visible("#privacy-band"), true);
  await ui.click("#btn-grant-mic");
  assert.equal(ui.callsOf("request_microphone_permission").length, 1);
  assert.equal(ui.$("#mic-status-pill").classList.contains("granted"), true);

  state.permissions.accessibility = true;
  await ui.click("#btn-grant-ax");
  assert.equal(ui.callsOf("request_accessibility_permission").length, 1);
  assert.equal(ui.$("#ax-status-pill").classList.contains("granted"), true);

  // Completion card + Open Hub & Settings
  await ui.click("#btn-continue");
  assert.equal(ui.visible("#completion-view"), true);
  await ui.click("#comp-prefs");
  assert.deepEqual(ui.callsOf("complete_onboarding"), [{ openHub: true }]);
  assert.equal(state.settings.onboarding_completed, true);
});
