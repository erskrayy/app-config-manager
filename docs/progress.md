# SDD ledger — plan: /home/erskrayy/app-config-manager-plan.md

Scope: task 1 only, as proposed in the conversation and authorized by «делай».
Stack: Tauri 2, Rust, React/TypeScript, Vite. SQLite starts in task 2.
Pre-flight: task 1 InventoryReport feeds task 2 reconciliation. Preserve source errors separately; failed sources must never look like successful empty scans.
Pre-flight: stage 1 config_support is none; discovery does not grant configuration editing capabilities.
Workspace: new repository on feat/inventory; no pre-existing project or live configuration changes.
Ruling: the existing plan and user's go-ahead settle the design; do not repeat the design interview.
Ruling: use Flatpak's installation column plus branch and architecture in stable IDs; display package/foreign provenance separately from installed versions. Foreign does not imply AUR origin.
Tests catch dropped epochs/revisions, malformed parsing, collapsed installation identities, source failures wiping unrelated programs, unbounded commands, search filtering, and stale UI after failed rescan.

RED evidence: parser suite 3 failed; runner suite 4 failed; aggregation tests 2 failed; UI suite 2 failed against empty implementations. Identity/parser characterization passes additionally cover same-name installations and branches.
GREEN evidence: core and desktop Rust suites 10 passed, UI suite 2 passed; npm run build passed TypeScript and Vite.
Build corrections: ts-rs 12 decl requires Config; Tauri requires a default PNG icon. Corrected generator API and generated local icon from SVG. Initial build errors resolved.
Task 1 native acceptance: built with npm run tauri -- build --debug --no-bundle; launched the resulting executable without Vite. 1468 applications: pacman 1447, flatpak 21, zero source errors. AT-SPI verified 21 rows after Flatpak filter and Firefox 158.0 details, including “Не проверяется”. Compositor confirms mapped Wayland window, 1280×840. Evidence in docs/evidence/.
Final review: fresh general agent read-only review found no important issues.
Final: minor (deferred): Flatpak active is an abbreviated commit; before task 2 revision reconciliation obtain the full commit rather than treating this abbreviation as exact revision identity.
Ruling: manual-entry persistence and settings/history remain future work; stage 1 does not synthesize manual entries or read arbitrary config files. Cost if wrong: manual-only apps require the next implementation stage.

Task 1: complete — final cargo test --manifest-path src-tauri/Cargo.toml --features custom-protocol: 10 passed, 0 failed; cargo fmt --check passed. npm test: 2 passed; npm run build: TypeScript and Vite passed; Tauri debug executable built and verified in native Wayland window. Commit: feat: add installed application inventory.
No global Git author identity was configured; this implementation commit uses the explicit local agent author OpenCode <opencode@localhost> without changing global configuration.

2026-12-10 UI revision requested by user: complete visual redesign with unslop, less interface prose, preserve package explanation. Removed sidebar, hero, summary strip, oversized rows and future-feature notices. Added dense full-height table, header search, source tabs, neutral palette and separate description panel. No file moves or project reorganization.
Descriptions: selected inventory ID resolves locally, then fixed argv reads pacman -Qi or flatpak info with matching installation/architecture/branch. No network or generated explanations. Request cancellation guard prevents stale descriptions after selection changes.
Verification RED→GREEN: 2 description parser tests failed against empty parsers; 2 UI description scenarios failed before integration. Final core suite 12 passed, UI suite 3 passed, TypeScript/Vite build passed.
Native verification: rebuilt Tauri debug executable, restarted only the earlier app process, verified 21 Flatpak rows and Firefox summary “Fast, Private & Safe Web Browser” through AT-SPI. Moved the application fully onto the monitor before inspecting its 1280×840 screenshot. Evidence: docs/evidence/redesign-native.png and redesign-acceptance.json. Desktop Rust suite 12 passed; git diff --check passed.
