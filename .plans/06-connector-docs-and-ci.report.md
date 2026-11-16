Implemented plan 06. Connectors are documented, threat-modeled and tested in CI.

What changed:
- **CI** (`.github/workflows/ci.yml`): new `connectors-python` job on ubuntu-latest with a `vklass` / `google` matrix, Python 3.12, the connector's pinned requirements plus pytest, then `python -m pytest connectors/<name>/tests`. The existing `check` job is untouched.
- **Threat model** (`docs/THREAT_MODEL.md`): connectors are in scope (runtime list and Focus paths), a new `### Connectors` subsection covers child processes, Keys-held password, browser sessions, the Experimental gate, the installer, Camoufox's global cache, and door scopes; added TM-011 (malicious package), TM-012 (session theft), TM-013 (prompt injection through scraped content) and TM-014 (pip / `camoufox fetch` supply chain), and updated the Quality check boundaries.
- **README**: new Calendar and Mail section (read-only, Experimental switch, Setup panel, one-click Install), the "developed separately" line replaced with connector test instructions and the `connectors/README.md` link, and the Planned line no longer says Calendar is built separately.
- **ROADMAP**: the Calendar status row reflects the built browser connectors; 4.4 is done, 4.7 and 4.11 are marked superseded by decisions 0008/0009, 4.12 is marked not built, and 4.13 is marked partly done with the Calendar/Contacts gap named.
- **Decisions**: new `docs/decisions/0010-connector-secrets-and-experimental-gate.md`; decision 0009's profile paragraph and packaging decision now describe one-click setup; ARCHITECTURE section 9 no longer claims connectors keep nothing on disk and links 0010.
- **Backlog**: item 6 is checked.

Verification:
- `python3 -c "import yaml;yaml.safe_load(open('.github/workflows/ci.yml'))"` passes.
- Fresh venvs with only each connector's requirements and pytest: vklass 17 passed, google 14 passed.
- `grep` for "built separately", "keep nothing on disk" and "No packaging yet" is clean.
- `git diff --stat` touches only `.github/`, `docs/`, `README.md` and `.plans/`.

Deviation worth noting: plan 06 asked to say sessions now live in the data folder, but the code still keeps the Google profile in `connectors/google/.session/` (only Vklass moved, per plan 03). The threat model, decision 0009 and decision 0010 document that accurately as a known gap instead of claiming otherwise.
