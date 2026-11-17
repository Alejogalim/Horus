# Backlog

Integrating PR #11 (Vklass and Google connectors, Organizer, Mail) into Horus. Order matters.

1. [x] `01-integrate-connectors-pr.md`: merge, resolve conflicts, rename his Inbox to Mail, renumber migrations to 12 and 13.
2. [x] `02-door-calendar-mail.md`: Door: `list_events(from, to)` with scope `calendar:read` and a Mail read tool with `mail:read`; locked and log apply; Private = per-source "Hidden from apps" switch; on by default for new pairings only (existing apps untouched).
3. [x] `03-secrets-to-keys.md`: Secrets to Keys: the Vklass password becomes a Keys entry "used by Vklass"; browser sessions move to the data folder (0700), out of backups, deleted at sign-out.
4. [x] `04-experimental-switch.md`: "Experimental connectors" switch in the Vault panel (off by default, gates the Connector area and all spawning) + Setup status panel for missing Python/packages/Camoufox; connector sources bundled in release builds (connectors are NOT left out).
5. [x] `05-one-click-setup.md`: One-click setup: build a venv in the data dir from system python3, pip install, `camoufox fetch`, so packaged builds work without the checkout. Note: the Camoufox browser lives in its own global cache (platformdirs), outside the data dir; plan 06 documents it.
6. [x] `06-connector-docs-and-ci.md`: Threat model chapter for connectors, README, roadmap and decision docs, and a `pytest` job in CI.
7. [x] `07-local-release.md`: Local release: one script builds and installs Horus for the current user with a launcher entry and the app icon (Linux, my computer).
8. [ ] `08-release-installers.md`: Release installers: a tag-triggered GitHub Actions workflow builds Linux (AppImage, deb) and Windows (exe, msi) installers into a draft Release, unsigned, with checksums.

Not planned yet: Windows support for the door socket and sleep lock; official ICS connector as a fallback.
