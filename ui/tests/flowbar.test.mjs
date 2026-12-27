import { test } from "node:test";
import assert from "node:assert/strict";
import { mount, DEFAULT_SETTINGS } from "./support/harness.mjs";

function bar(settings = {}) {
  return mount("flowbar", {
    settings_get: () => ({ settings: { ...DEFAULT_SETTINGS, ...settings }, version: "0.1.0", permissions_ok: true }),
    session_action: () => null,
  });
}
const pillShown = (ui) => ui.visible("#bar") && !ui.$("#bar").classList.contains("gone");
const heights = (ui) => ui.$$("#wave i").map((b) => parseInt(b.style.height, 10));

test("flowbar hidden when idle", async () => {
  const off = await bar({ show_flow_bar: false });
  assert.equal(pillShown(off), false, "idle with the setting off shows nothing");
  await off.emit("session:state", { state: "recording", level: 0 });
  assert.equal(pillShown(off), true, "recording shows the pill even with the setting off");
  await off.emit("session:state", { state: "idle" });
  assert.equal(pillShown(off), false);

  const on = await bar({ show_flow_bar: true });
  assert.equal(pillShown(on), true, "idle with the setting on shows the resting pill");
  assert.equal(on.$("#bar").dataset.state, "idle");
});

test("flowbar wave and buttons", async () => {
  const ui = await bar();
  await ui.emit("session:state", { state: "recording", level: 0 });
  assert.equal(ui.$("#bar").dataset.state, "recording");
  assert.equal(ui.visible("#wave"), true);
  assert.equal(ui.visible("#cancel"), false, "push-to-talk has no buttons");
  assert.equal(ui.visible("#confirm"), false);
  assert.equal(ui.$$("#wave i").length, 10);

  const silent = heights(ui);
  await ui.emit("session:level", 0.9);
  const loud = heights(ui);
  await ui.emit("session:level", 0.3);
  const soft = heights(ui);
  loud.forEach((h, i) => {
    assert.ok(h > soft[i], `bar ${i}: ${h} at 0.9 is taller than ${soft[i]} at 0.3`);
    assert.ok(soft[i] > silent[i], `bar ${i}: ${soft[i]} at 0.3 is taller than ${silent[i]} at 0`);
  });

  await ui.emit("session:state", { state: "locked", level: 0.5 });
  assert.equal(ui.$("#bar").dataset.state, "locked");
  assert.equal(ui.visible("#wave"), true);
  assert.equal(ui.visible("#cancel"), true, "hands-free shows cancel");
  assert.equal(ui.visible("#confirm"), true, "hands-free shows confirm");
});

test("flowbar cancel and confirm", async () => {
  const ui = await bar();
  await ui.emit("session:state", { state: "locked", level: 0 });
  await ui.click("#cancel");
  assert.deepEqual(ui.callsOf("session_action"), [{ action: "cancel" }]);
  await ui.click("#confirm");
  assert.deepEqual(ui.callsOf("session_action"), [{ action: "cancel" }, { action: "confirm" }]);
});

test("flowbar undo", async () => {
  const ui = await bar();
  await ui.emit("session:state", { state: "recording", level: 0.4 });
  assert.equal(ui.visible("#cancelled"), false);
  await ui.emit("session:state", { state: "cancelled" });
  assert.equal(ui.visible("#cancelled"), true);
  assert.equal(ui.$("#cancelled-text").textContent, "Transcript cancelled");
  assert.equal(ui.$("#undo").textContent, "Undo");
  assert.equal(pillShown(ui), false, "the notice replaces the pill");
  await ui.click("#undo");
  assert.deepEqual(ui.callsOf("session_action"), [{ action: "undo" }]);
});

test("flowbar processing", async () => {
  const ui = await bar();
  await ui.emit("session:state", { state: "locked", level: 0.4 });
  await ui.emit("session:state", { state: "processing" });
  assert.equal(ui.$("#bar").dataset.state, "processing");
  assert.equal(pillShown(ui), true);
  assert.equal(ui.visible("#processing"), true);
  assert.equal(ui.visible("#wave"), false);
  assert.equal(ui.visible("#cancel"), false);
  assert.equal(ui.visible("#confirm"), false);
  await ui.emit("session:state", { state: "idle" });
  assert.equal(ui.visible("#processing"), false);
});

test("flowbar error notice", async () => {
  const ui = await bar();
  assert.equal(ui.visible("#error-notice"), false);
  await ui.emit("session:notice", { code: "microphone_silent", message: "Microphone sent no audio (muted?)", level: "warning" });
  assert.equal(ui.visible("#error-notice"), true);
  assert.equal(ui.$("#error-text").textContent, "Microphone sent no audio (muted?)");
  assert.equal(pillShown(ui), false);
  await ui.emit("session:state", { state: "recording", level: 0.2 });
  assert.equal(ui.visible("#error-notice"), false, "starting a new recording clears the notice");
});
