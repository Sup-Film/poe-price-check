# CLAUDE.md

PoE Price Check: Path of Exile 2 price overlay.

All comments, docstrings, UI strings, and docs are in **Thai**.

Run `py -m unittest discover -s tests -v` after any change. `tests/test_guardrails.py` enforces project rules: fix the code, not the test.

## Product limits (need the user's approval to change)

The program is a **read-only screen overlay** (`SECURITY.md`). No new network hosts, telemetry, packet sniffing, downloading and running code, or anything that acts on the game or places trades. GGG's developer policy (pathofexile.com/developer/docs#policy) allows reading the screen or clipboard only once per manual key press: no timers, no repeated or automatic scans. Tests catch only part of this.

Before adding a poe.ninja category, check its item names: generic ones cause false prefix matches on in-game UI labels.
