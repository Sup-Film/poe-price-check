# CLAUDE.md

PoE Price Check: Windows-only Path of Exile 2 price overlay (screenshot → OCR → poe.ninja prices).

All comments, docstrings, UI strings, and docs are in **Thai**.

Run tests after any change: `py -m unittest discover -s tests -v`. Project rules are enforced by `tests/test_guardrails.py`; fix the code, not the rule. Tests stay offline (no network, no screen capture).

Release steps: see the header of `.github/workflows/release.yml`.

## Product limits (need the user's approval to change)

The program is a **read-only screen overlay** (`SECURITY.md`). No new network hosts, telemetry, packet sniffing, downloading and running code, or anything that acts on the game or places trades. Tests catch only part of this.

## poe.ninja categories

Item names come from the API, so new items need no code change. A new category needs an entry in `EXCHANGE_TYPES`/`UNIQUE_TYPES` (`poe_price/client.py`); no API lists categories, so check the site sidebar. Categories with generic names cause false prefix matches on in-game UI labels.
