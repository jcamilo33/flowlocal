# LESSONS - auto-maintained by scripts/lessons.py

> Machine-owned. Do NOT hand-edit. Changes are overwritten on the next `lessons.py` write.
> Canonical state lives in `.specs/lessons.json`. Edit lessons only via the script.
> promote_threshold=2 distinct features · window_days=45 · quarantine_threshold=2

## Confirmed (load these at Plan/Checks)

Corroborated across multiple features. Safe to apply as guidance.

_none_

## Candidates (under observation - do NOT load as guidance yet)

Seen once or not yet corroborated. Tracked, not trusted.

### L-001 - A global-key rule that lives in the shell needs its own proof on the key classifier; a core pipeline test does not see which keys reach it.
- signal: `surviving_mutant` · recurrence: 1 feature(s) · scope: `shell` · harmful: 0
- features: flowlocal
- evidence: C14 / src-tauri/src/hotkeys.rs (shell)
- last seen: 2026-11-11T13:45:12Z

### L-002 - A whole-word rule is asserted on both sides of the phrase: one example glued on the left, one glued on the right.
- signal: `surviving_mutant` · recurrence: 1 feature(s) · scope: `core` · harmful: 0
- features: flowlocal
- evidence: C20 / crates/core/src/format.rs (core)
- last seen: 2026-11-11T13:45:12Z

### L-003 - When a criterion says an action updates another area, the test asserts that area after the action, not only the list it removed from.
- signal: `surviving_mutant` · recurrence: 1 feature(s) · scope: `ui` · harmful: 0
- features: flowlocal
- evidence: C45 / ui/src/hub.js (ui)
- last seen: 2026-11-11T13:45:12Z

### L-004 - Non-speech filters are tested with the model's real outputs in the user's language (parenthesised sounds, music notes, bare punctuation), not only the English tokens.
- signal: `ac_gap` · recurrence: 1 feature(s) · scope: `core` · harmful: 0
- features: flowlocal
- evidence: AC 9, AC 15 / format.rs (core)
- last seen: 2026-11-11T13:45:12Z

### L-005 - Read every label in a binding capture before writing the check; a label that departs from it is asked and listed in Differences from the source.
- signal: `spec_deviation` · recurrence: 1 feature(s) · scope: `ui` · harmful: 0
- features: flowlocal
- evidence: C59 / captures/settings-general.png (ui)
- last seen: 2026-11-11T13:45:12Z

### L-006 - A claim about what an external engine receives is proven through the engine, by an output that changes with the input, not by how the string is built.
- signal: `spec_precision_gap` · recurrence: 1 feature(s) · scope: `engine` · harmful: 0
- features: flowlocal
- evidence: C24 / crates/engine/tests/transcribe.rs (engine)
- last seen: 2026-11-11T13:45:12Z

## Quarantined (failed when applied - ignore)

A confirmed lesson that recurred alongside failure. Kept for the maintainer to review.

_none_
