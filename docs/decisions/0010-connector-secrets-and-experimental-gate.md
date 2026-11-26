# 0010 - Connector secrets live in Keys, and an Experimental switch gates the connectors

Date: 2026-11-16. Status: accepted for the Vklass and Google browser
connectors.

## Decision

1. **The Vklass password is a Keys entry.** Saving the sign-in creates one key
   named "Vklass sign-in" with `used_by = "Vklass"`, and writes it only after
   `check_auth` succeeds. Horus keeps the pair in memory for the unlocked
   session and passes it in the connector's initial `configure`; the connector
   never writes credentials to disk. Signing out with "remove credentials"
   moves the entry to Keys trash. An old `credentials.json` is deleted at
   startup.
2. **Browser sessions live outside the vault, in a private folder.** Vklass
   keeps its `storage_state.json` under
   `<data>/connectors/vklass/session` (folder 0700, file 0600). The folder is
   never copied into a backup, and sign-out deletes it. Google keeps its
   profile under `<data>/connectors/google/session` the same way (0700,
   `HORUS_GOOGLE_SESSION_DIR` overrides it); sign-out clears it. Camoufox
   itself lives in its global cache (platformdirs, for example
   `~/.cache/camoufox`), outside the data folder, so Horus backups and
   "Remove environment" leave it alone.
3. **"Experimental connectors" is off by default.** The switch lives in the
   Vault panel, is stored in the unlocked vault, and gates the Connector area,
   every process spawn and the installer. Turning it off stops running
   connectors; the setting survives lock and unlock.
4. **A Setup panel names what is missing.** When the switch is on and Python,
   the pinned packages or Camoufox are absent, the Connector screen lists each
   problem with a plain sentence and its fix. "Check again" re-runs the probe.
5. **One-click setup builds the environment under the data folder.** Install
   uses the system Python (3.10 or newer) to create
   `<data>/connectors/<name>/.venv`, installs the pinned requirements with
   `pip`, and runs `camoufox fetch`, streaming each step's output to the panel.
   One install runs at a time, only for `vklass` and `google`, and never as
   root. A failure leaves the venv in place for a retry; "Remove environment"
   deletes only a canonical path inside `<data>/connectors`.
6. **Connector sources ship in release builds.** The bundle carries each
   connector's `run.py`, `requirements.txt` and `src/` under
   `connectors/<name>/`; no build omits the connectors. The venv is not
   bundled and is created by the installer.
7. **Events and mail leave through the door only on read scopes.**
   `list_events` requires `calendar:read` and `list_mail` requires
   `mail:read`. A source marked "Hidden from apps" contributes nothing, and
   connector content is treated as untrusted input.

## Why not the alternatives

- **Keep credentials in a connector-owned file.** That is a plaintext password
  next to the connector, outside the vault and its backups. Keys is encrypted,
  survives a lock, and has no door.
- **Store the browser session in the vault.** A browser profile is large,
  changes on every launch and holds binary state. Putting it in the encrypted
  database would bloat every backup and rewrite for no confidentiality gain
  over a 0700 folder outside backups.
- **Leave the connectors on all the time.** A headless browser is a large,
  moving attack surface, and the connectors are unfinished. Off by default
  means no Python process starts until the owner asks for one.
- **Bundle Python and Camoufox with the app.** That bloats every release and
  still needs per-platform builds. Downloading once on an explicit click and
  pinning the versions keeps the release small; the trade-off is the supply
  chain in TM-014.
- **Ship a build without connectors.** Decisions 0008 and 0009 made the
  browser connectors a supported feature, so a release that leaves them out
  would be a different product.

## Consequences

- The connector needs Python 3.10 or newer. Without it the Setup panel explains
  what to install instead of failing at sync time.
- A packaged build works without a checkout once Install finishes; a
  development checkout keeps using its own `.venv`.
- The data folder now holds browser sessions (Vklass and Google) that must be
  protected like a password. They are excluded from backups on purpose, so
  restoring a backup does not restore a sign-in.
- The Camoufox cache is outside the data folder and outside backups. Neither a
  restore nor "Remove environment" deletes it.
- Decision 0009's deferred-packaging note is superseded: the installer is the
  packaging path for the Python environment.
- The Google profile now lives under the data folder like the Vklass session
  (`HORUS_GOOGLE_SESSION_DIR`); a profile from an older build stays in the
  connector's `.session/` folder until the owner signs in again.

## Related

- `docs/THREAT_MODEL.md` (TM-011 to TM-014)
- `docs/decisions/0008-vklass-connector.md`
- `docs/decisions/0009-google-browser-connector.md`
