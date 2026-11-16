# 06 Connector docs, threat model and pytest CI

## Goal
Connectors are documented, threat-modeled and tested in CI: a PR shows a green `connectors-python` check, and the docs match what plans 01 to 05 built.

## Scope (vertical slice)
CI workflow + docs only. Work in `/home/alejogalim/Documents/Projects/Horus`. Run after plan 05 (read it and the code it added to describe the real installer). **Out of scope:** any code change, a Windows CI matrix, publishing releases, the official ICS fallback.

## Implementation
1. **CI** `.github/workflows/ci.yml`: add job `connectors-python` (ubuntu-latest), matrix `connector: [vklass, google]`: `actions/checkout@v4`, `actions/setup-python@v5` with python 3.12, `pip install -r connectors/${{ matrix.connector }}/requirements.txt pytest`, then `python -m pytest connectors/${{ matrix.connector }}/tests`. No `camoufox fetch` (tests use fixtures). Runs on every PR, no path filter. Do not touch the existing `check` job.
2. **`docs/THREAT_MODEL.md`**: remove "the connectors' own sign-in and sync (`connectors/`)" from Out of scope (line ~12; keep dev tooling and tests). Add a `### Connectors` subsection to System model and a `Connectors` entry in Focus paths. Cover: connector = child process with the user's privileges, no vault keys, output validated against the contract before storing; Vklass password in Keys and passed via `configure`; browser sessions are bearer tokens in the data folder (0700), outside backups, deleted at sign-out; Experimental switch (off by default) gates all spawning; pinned requirements, Camoufox download and system Python as supply chain; events and mail reach apps only via `calendar:read` / `mail:read` and per-source "Hidden from apps". Add rows TM-011 to TM-014 to the threat table, same columns as existing rows: malicious or compromised connector package; session theft from the data folder; scraped content carrying instructions to an agent (prompt injection through the door); tampering with the pip / `camoufox fetch` downloads in one-click setup. Update the Quality check line listing covered boundaries.
3. **`README.md`**: "What Horus does today" gets Calendar and Mail from Vklass and Google (read-only, Experimental switch, Setup panel and one-click install). Replace the "developed separately" sentence (line ~67) with how to run connector tests: `python -m pytest connectors/<name>/tests` in that connector's venv, and link `connectors/README.md`. Keep the note about old schema 3 and 4 vaults.
4. **`docs/ROADMAP.md`**: in "Where things stand", change the Calendar row to the real state (Vklass and Google browser connectors, Door `list_events` and `list_mail`, secrets in Keys, Experimental switch, one-click setup). In Feature 4, mark 4.4, 4.7, 4.11, 4.12 and 4.13 done or "superseded by decisions 0008 and 0009" (check each against the code before marking). Leave 4.5 and the 4E ideas as they are.
5. **Decisions**: new `docs/decisions/0010-connector-secrets-and-experimental-gate.md` (format of 0009: title, Date 2026-11-16, Status accepted, Decision numbered list, Why not the alternatives) covering plan 03 (password in Keys, sessions in data dir) and plan 04 (Experimental switch, Setup status, sources bundled in release builds). In `0009-google-browser-connector.md` rewrite decision 7 and the session path in decision 4 to say one-click setup (plan 05) builds the venv in the data dir and sessions now live in the data folder. In `docs/ARCHITECTURE.md` section 9 fix "Connectors keep nothing on disk" (browser sessions are kept in the data folder) and add a link to 0010.
6. Mark item 6 `[x]` in `.plans/BACKLOG.md`.

## Acceptance criteria
- [ ] `ci.yml` is valid YAML and has the `connectors-python` job with both matrix entries.
- [ ] Both connectors' tests pass locally from a fresh venv with only the pinned requirements and pytest.
- [ ] Threat model has the Connectors section and TM-011 to TM-014, and no longer lists connectors as out of scope.
- [ ] README, ROADMAP, ARCHITECTURE section 9 and decision 0009 no longer contradict the code (no "built separately", "keep nothing on disk", "No packaging yet").
- [ ] Decision 0010 exists and is linked from ARCHITECTURE.
- [ ] No source file under `crates/`, `apps/` or `connectors/` changed.

## Verify
```
python -c "import yaml;yaml.safe_load(open('.github/workflows/ci.yml'))"
python3 -m venv /tmp/v06 && /tmp/v06/bin/pip install -r connectors/vklass/requirements.txt pytest && /tmp/v06/bin/python -m pytest connectors/vklass/tests
python3 -m venv /tmp/g06 && /tmp/g06/bin/pip install -r connectors/google/requirements.txt pytest && /tmp/g06/bin/python -m pytest connectors/google/tests
git diff --stat   # only .github/, docs/, README.md, .plans/
grep -n "built separately\|keep nothing on disk\|No packaging yet" README.md docs/*.md docs/decisions/*.md
```
Tests green, grep returns nothing, the diff touches no code.

## Notes
- Tests must pass without `camoufox fetch` or a network browser; if one needs the browser, skip it in CI with a marker and report it, don't install Camoufox.
- Verify claims against code before writing them (Door scope names in `crates/horus-core/src/door/calendar.rs`, `mail.rs`; session paths in the connector host). Do not invent behaviour.
- Existing TM rows use ids up to TM-010; keep the calibration scale (low/medium/high).
- Keep the threat model concise; one table row per threat.
- Plan 05 note: the Camoufox browser lives in its own global cache (platformdirs), outside the data dir, and is not covered by Horus backups or deletion. Document this in the threat model (TM-014 and the Connectors section) and in decision 0010.
- Plans 04 and 05 are already in this branch; read their code and reports (`.plans/05-one-click-setup.report.md`) to describe them accurately.
