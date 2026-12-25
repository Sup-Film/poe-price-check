# CLAUDE.md

PoE Price Check: Path of Exile 2 price overlay.

Rust, one crate. The only dependencies are `windows` and `serde_json`. `unsafe` and Windows calls live in `src/win/`; everything else is plain computation.

All comments, doc comments, UI strings, and docs are in **Thai**.

After any change run `cargo fmt`, `cargo clippy --all-targets`, and `cargo test`. A change to `.md` files only needs none of them. `tests/guardrails.rs` enforces project rules: fix the code, not the test.

The user works on the same laptop, often with several agent sessions open: check CPU and RAM first, and run one heavy command (cargo, model checker, exam) at a time across all sessions. In omp's `bash`, `flock "$LOCALAPPDATA/Temp/ppc-heavy.lock" <command>` waits for its turn. A shell without `flock` checks that no other `cargo` is running first.

F9 has two text readers: Windows OCR for an English client, and an embedded OpenThai model (`models/thai-ocr`, run by Windows ML) for a Thai client. In Thai mode never fall back to Windows OCR: it cannot read the Thai part of "Exalted Orb ชั้นสูง", which risks the price of the plain "Exalted Orb". Use the `thai-ocr` skill to score changes or refresh the name table.

## Product limits (need the user's approval to change)

The program is a **read-only screen overlay** (`SECURITY.md`). No new network hosts, telemetry, packet sniffing, downloading and running code, or anything that acts on the game or places trades. GGG's developer policy (pathofexile.com/developer/docs#policy) allows reading the screen or clipboard only once per manual key press: no timers, no repeated or automatic scans. Tests catch only part of this.

Before adding a poe.ninja category, check its item names: generic ones cause false prefix matches on in-game UI labels.
