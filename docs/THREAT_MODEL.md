# Horus threat model

Date: 15 November 2026. Scope: the desktop app (`apps/desktop`, `apps/desktop/src-tauri`), the core (`crates/horus-core`), the MCP helper (`crates/horus-mcp`). Method: repository-grounded threat modelling; every claim carries an evidence anchor. This is a living document: update it when the door, the stores or the release process change.

## Executive summary

Horus protects data **at rest** (a stolen disk, a copied data folder, a stolen backup) and **at the door** (other apps see only what the owner scoped, never Keys, never anything while the vault is locked, except Projects by design). It does **not** protect against malware that already runs as the owner while the vault is unlocked: that code can read decrypted memory, log the passphrase and use the same door. The most important risks are therefore (1) a malicious or over-trusted process in the owner's session, (2) apps paired with scopes wider than needed, especially with the cloud switch on, (3) the deliberately unencrypted Projects store, (4) plaintext copies that must exist for external editors, and (5) the supply chain of an open-source app that other people will download. State-level spyware (Pegasus class) is out of scope: no desktop application can defend against an attacker who controls the operating system.

## Scope and assumptions

- **In scope (runtime):** vault and key handling (`crates/horus-core/src/vault`), the door (`crates/horus-core/src/door`, `apps/desktop/src-tauri/src/door_server.rs`, `crates/horus-mcp`), Life, collections, Keys, Documents, calendar, mail, Projects stores, the connectors (`connectors/`, `apps/desktop/src-tauri/src/connector_host.rs`, `connector_install.rs`), backups, the webview and its CSP, the hardening listeners (`apps/desktop/src-tauri/src/hardening`).
- **Out of scope:** development tooling and tests. CI and release are covered only where they affect what users download.
- **Assumptions (confirmed by the owner on 15 Nov 2026 unless marked):** the owner's laptop has full-disk encryption and is physically safe; a collaborator uses a tower PC (disk encryption not stated: assumed **not** encrypted, shared home folder not assumed); the repository will be free and open source, so people the owner does not know may install it later; paired apps are authorised but not fully trusted; Projects are intentionally unencrypted (decision 0004). *Unconfirmed:* whether the cloud switch of any app will be turned on.
- **Open questions that change the ranking:** does any paired app get the cloud switch; will releases be built and signed by CI; will the tower PC use disk encryption.

## System model

### Primary components

- **Webview (React/Tiptap)**: UI only, no keys, no file paths. CSP `default-src 'self'` (`apps/desktop/src-tauri/tauri.conf.json`).
- **Tauri backend (Rust)**: owns keys, files and databases; one permission per command (`apps/desktop/src-tauri/capabilities/default.json`).
- **Vault** (`vault.db`, SQLCipher): Life, collections, Keys, Documents metadata, apps registry, access log. Key from Argon2id (default 64 MiB, 3 iterations; `KdfParams::DEFAULT` in `crates/horus-core/src/vault/mod.rs`) plus a recovery key.
- **Document store** (`files/`): XChaCha20-Poly1305 chunks with per-file wrapped keys (`crates/horus-core/src/domain/documents/filestore.rs`).
- **`projects.db`**: plain SQLite (decision 0004), including a mirror of the apps that hold a Projects scope (id, name, token hash, scopes) so the door can authenticate while locked (`crates/horus-core/src/projects/mirror.rs`).
- **Door**: one tool registry behind a Unix socket (`<data>/door/door.sock`, directory 0700) used by `horus-mcp`, and an HTTP server on `127.0.0.1` (`apps/desktop/src-tauri/src/door_server.rs`). Bearer tokens stored hashed, constant-time compare (`crates/horus-core/src/door/apps.rs`), rate limit (`door/ratelimit.rs`), scopes and Private (`door/visibility.rs`), access log.
- **Backups**: daily copies, optional second folder, retention, one verification each (`crates/horus-core/src/domain/backup.rs`).
- **Hardening**: one lock path for the Lock button, idle timer, sleep and screen-lock events (`apps/desktop/src-tauri/src/commands.rs` `lock_vault`, `hardening/`).
- **External editor sessions**: decrypted temporary copy for Word/LibreOffice (`domain/documents/session.rs`).

### Connectors

Vklass and Google run as **child processes with the owner's privileges**. Horus starts them over MCP stdio and never gives them vault keys; their events, messages and notifications are validated against the connector contract before anything is stored. The Vklass username and password are a Keys entry ("Vklass sign-in") and are passed to the process in the initial `configure` call (`connectors/vklass`, `apps/desktop/src-tauri/src/connector_host.rs`).

Browser sessions are bearer tokens. Vklass keeps its session under `<data>/connectors/vklass/session` (0700, outside backups), and sign-out deletes it. Google keeps its profile under `<data>/connectors/google/session` the same way (0700, outside backups; `HORUS_GOOGLE_SESSION_DIR` overrides it); sign-out clears it. The Camoufox browser itself lives in Camoufox's global cache (platformdirs, for example `~/.cache/camoufox`), outside the data folder, so Horus backups and "Remove environment" do not touch it.

The **Experimental connectors** switch is off by default and gates every process spawn and the installer. Requirements are pinned. One-click setup uses the system Python (3.10 or newer) to build `<data>/connectors/<name>/.venv`, installs the pinned requirements with `pip`, and downloads the browser with `camoufox fetch`; the venv sits outside backups and is removed only by "Remove environment". Connector events and mail reach paired apps only through `list_events` (`calendar:read`) and `list_mail` (`mail:read`), and a source the owner marks **Hidden from apps** contributes nothing.

### Data flows and trust boundaries

- Owner → webview → Tauri commands: typed IPC; the webview never sends file paths (native dialogs run in Rust); each command has one permission. CSP blocks remote scripts and connections.
- Webview → backend (passphrase, secrets on reveal): over IPC, in webview memory only while shown; Keys secrets are returned only by `key_reveal`.
- Paired app → door (socket or `127.0.0.1` HTTP): token (shown once, stored as hash), scopes (sections, tags, subtrees, collections, document folders), Private filter on every result, rate limit, size cap on requests (`wire::MAX_REQUEST_BYTES`), every request logged. Locked vault: only Projects tools answer.
- Backend → disk: vault.db (encrypted), `files/` (encrypted), `projects.db` (**plain**), backups (encrypted copies, plain `projects.db` copy), temp editor copies (**plain**, mode 0600 in a 0700 folder).
- Backend → internet: only the opt-in Have I Been Pwned range query (5-character hash prefix) and the model download on explicit click (`crates/horus-core` `ureq` with rustls). No telemetry.
- System bus → backend: logind and screensaver signals trigger the lock path.

**Calendar and mail.** Events and messages are vault data reached through the same door. They leave the vault only through `list_events` and `list_mail` (`crates/horus-core/src/door/calendar.rs`, `door/mail.rs`), only for an app holding `calendar:read` or `mail:read`, and only from sources the owner has not marked **Hidden from apps**; naming a hidden source returns nothing. A message body is capped at 200,000 characters (`MAX_DOOR_TEXT_CHARS`) and flagged when cut, connector links and ids never leave, and each call writes its item count to the access log like every other door request.

#### Diagram

```mermaid
flowchart LR
  subgraph Owner_session
    UI["Webview UI"]
    BE["Tauri backend"]
    ED["External editor"]
  end
  subgraph Local_apps
    APP["Paired app"]
    MCP["MCP helper"]
  end
  subgraph Disk
    VAULT["Encrypted vault and files"]
    PROJ["Plain projects store"]
    BAK["Backups"]
    TMP["Temp editor copies"]
  end
  NET["Internet opt in only"]
  UI --> BE
  APP --> MCP
  MCP --> BE
  APP --> BE
  BE --> VAULT
  BE --> PROJ
  BE --> BAK
  BE --> TMP
  ED --> TMP
  BE --> NET
```

## Assets and security objectives

| Asset | Why it matters | Objective |
|---|---|---|
| Passphrase and recovery key | Unlock everything | C |
| Life pages, collections, Journal, People, Expenses | Most personal data | C, I |
| Keys (passwords, API keys, secure notes) | Direct account takeover | C, I |
| Documents (encrypted files) | Personal and school files | C, I |
| Embeddings and search indexes (in vault) | Reveal content indirectly | C |
| App tokens and scopes | Gate what other apps read | C, I |
| Projects data (`projects.db`) | Code context, notes; plain by design | I, A (C accepted) |
| Backups (both folders) | Second copy of everything | C, I, A |
| Access log | Detect misuse | I |
| Release artifacts | What other people install | I |

## Attacker model

### Capabilities

- Code running as the owner on the same machine (malicious package, extension, script) that can connect to the socket or `127.0.0.1`, read the user's files, read `projects.db`, the data folder and backups, and watch the clipboard.
- A thief or finder of a powered-off device, a copied backup, or a cloud drive that holds the backup folder.
- A paired app that is authorised but buggy, prompt-injected or compromised, within its scopes.
- A supply-chain attacker on a dependency or on the downloaded release, once other people install Horus.
- A malicious document or archive imported by the owner (parsers for PDF, DOCX, ODT, XLSX, ZIP).

### Non-capabilities

- No remote network attacker: nothing listens beyond `127.0.0.1` and a 0600 socket.
- No attacker with root or kernel control, no spyware with OS-level access (Pegasus class). Not defended; see TM-003.
- No physical attacker with a live, unlocked, running session.
- No access to Keys through the door: there is no tool, route or scope for it (test in `crates/horus-core/src/door/registry.rs`).

## Entry points and attack surfaces

| Surface | How reached | Trust boundary | Notes | Evidence |
|---|---|---|---|---|
| Door socket and HTTP | Local process with a token | Paired app → backend | Scopes, Private, rate limit, log | `door/service.rs`, `door_server.rs` |
| MCP helper | Launched by an MCP client | App → socket | Carries the token | `crates/horus-mcp` |
| Tauri IPC commands | Webview | Webview → backend | One permission each | `capabilities/default.json` |
| Importers: Markdown folder, CSV, documents | Owner picks files | File → parsers | Caps, symlink refusal, sanitizer, zip caps | `domain/transfer.rs`, `documents/extract.rs`, `documents/html.rs` |
| Document preview (HTML) | Opening a document | Parser → webview | Sanitised HTML | `documents/html.rs` `sanitize` |
| Temp editor copy | Open in editor | Backend → disk → editor | Plaintext while open | `documents/session.rs` |
| `projects.db` and mirror | Any process of the owner | Disk | Plain by design | `projects/mirror.rs` |
| Backups and second folder | Folder on disk or drive | Disk | Encrypted vault; plain `projects.db` | `domain/backup.rs` |
| System bus signals | D-Bus | Desktop → backend | Can force locks | `hardening/` |
| Passphrase entry | Unlock and change forms | Webview → backend | Strength meter over IPC | `hardening_commands.rs` |
| Release and updates | Download and install | Build → user | No updater yet, Linux CI only | `.github/workflows/ci.yml` |

## Top abuse paths

1. **Session malware reads everything while unlocked.** Malware runs as the owner → waits for unlock → reads decrypted memory or logs the passphrase → exfiltrates Life, Keys, Documents. Impact: total loss of confidentiality.
2. **Over-scoped app leaks data.** An app is paired with broad scopes and the cloud switch on → a prompt injection makes it read many pages and documents → it sends them to a cloud model. Impact: personal data leaves the machine within allowed scopes.
3. **Projects store tampering.** A local process edits `projects.db` or the apps mirror → plants notes, tags, links or tour steps (and, if it can add a mirror row with a known token hash, a Projects-scoped identity) → a later agent trusts the planted context. Impact: integrity of what agents read; low confidentiality loss.
4. **Plaintext copies persist.** The owner edits a document in LibreOffice or Word → the editor leaves recovery or backup copies, or Horus crashes before cleanup → a thief or backup tool finds plaintext. Impact: exposure of a document.
5. **Backup theft.** A backup or the second folder is on a cloud drive or removable disk → the file is stolen → offline guessing of the passphrase; the plain `projects.db` copy is readable immediately. Impact: Projects exposed; vault exposed if the passphrase is weak.
6. **Malicious document.** The owner imports a crafted PDF, DOCX or ZIP → a parser bug or a decompression bomb → crash, hang or code execution in the backend. Impact: denial of service, possibly worse.
7. **Poisoned release.** An attacker compromises a dependency or the release channel → users install a build that exfiltrates secrets. Impact: compromise of every unlocked vault of that version.
8. **Forced locks.** A local process emits fake screensaver signals → Horus locks repeatedly → denial of service for the owner. Impact: annoyance only.

## Threat model table

| Threat ID | Threat source | Prerequisites | Threat action | Impact | Impacted assets | Existing controls (evidence) | Gaps | Recommended mitigations | Detection ideas | Likelihood | Impact severity | Priority |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| TM-001 | Process running as the owner | Code execution in the owner's session, vault unlocked | Read memory or the webview, capture the passphrase, use the door | Full disclosure of unlocked data | All encrypted assets | Auto-lock on idle, sleep and screen lock (`hardening/`); clipboard cleared at lock (`keys_commands.rs`) | Cannot stop a same-user attacker | Lock quickly; keep the idle timeout short; document the limit; later: OS-level isolation (separate user, Flatpak) | Access log shows unusual app activity | medium | high | high |
| TM-002 | Paired app (buggy, injected, compromised) | An app with a token and wide scopes, optionally the cloud switch | Read or search more than needed, then send it away | Disclosure within granted scopes | Life, collections, Documents text | Scopes, tags and subtree filters, Private, per-app allow-lists, rate limit, log (`door/visibility.rs`, `door/ratelimit.rs`) | No per-request approval, no volume alarm, cloud switch is advisory | Default scopes narrow; show "what this app read today" with volume; confirm cloud-allowed pairing; optional approval for bulk reads | Alert on unusual read counts per app | medium | high | high |
| TM-003 | State-level spyware or kernel-level malware | Compromise of the operating system | Anything: keylogging, memory read, screen capture | Total | All | None possible in the app | Out of scope by design | State it clearly to users; advise a separate device or OS for high-risk use | None from Horus | low | high | medium |
| TM-004 | Local process | Read access to the data folder | Read or edit `projects.db` and the apps mirror | Disclosure of project notes; planted context; identity injection if a hash is inserted | Projects data, app identities | Mirror holds only hashes and scopes (`projects/mirror.rs`); only the `door/` folder is 0700 today | Plain store by decision; mirror rows are not signed | Restrict data folder to 0700; MAC the mirror rows with a key kept while the vault is unlocked and re-verify at unlock; treat Projects notes from the store as untrusted input in agents | Integrity check at unlock; log mirror changes | medium | medium | medium |
| TM-005 | Thief or local process | Open document session, crash, or editor recovery copy | Read temporary plaintext copy | One document disclosed | Documents | 0700/0600 temp folder, overwrite-then-delete, cleanup at lock, exit and start (`session.rs`) | Editors keep their own recovery files; crash leaves a copy until next start | Prefer `XDG_RUNTIME_DIR` (tmpfs); warn in UI; a built-in editor later removes this | Report leftover folders at start | medium | medium | medium |
| TM-006 | Thief, cloud drive | A backup file reaches another party | Offline passphrase guessing; read plain `projects.db` copy | Vault exposure if passphrase weak; Projects exposed | Backups | Argon2id 64 MiB x3 (`vault/mod.rs`), recovery key, strength meter (V.4) | `projects.db` copy is plain; second folder may be unencrypted media | Encrypt the `projects.db` copy inside backups with the vault key; warn when the second folder is on a synced drive | Backup manifest lists destination type | medium | high | high |
| TM-007 | Crafted file | Owner imports or previews it | Parser bug, zip or XML bomb, script in preview | Crash, hang, possible code execution | Backend availability, integrity | Size, entry and nesting caps, sanitizer, CSP, no scripts (`documents/extract.rs`, `documents/html.rs`, `tauri.conf.json`) | Parsers are third-party crates (`pdf-extract`, `calamine`, `zip`, `quick-xml`) | Fuzz the extractors; run extraction in a separate process with limits; `cargo audit` in CI | Crash reports with file kind only | medium | medium | medium |
| TM-008 | Supply chain | Open-source dependency or release channel compromised | Malicious update or dependency | Compromise of every user | All | Exact version pins, Linux CI (`.github/workflows/ci.yml`), release installers built from a tag in CI with SHA256SUMS published in the draft release (`.github/workflows/release.yml`) | No `cargo audit` or `cargo deny`, no reproducible build, no signed releases, no updater; the Windows installers are unsigned, so the OS warns instead of verifying and a user who ignores SmartScreen has only the published checksums to rely on | Add `cargo deny`/`audit` and `pnpm audit` to CI; sign release artifacts; publish checksums; lockfile review; reproducible builds later | CI alerts on advisories | medium | high | high |
| TM-009 | Local process | D-Bus access | Fake lock signals | Repeated locks | Availability | Lock path only locks, never unlocks (`hardening/`) | None for DoS | Rate-limit auto-locks per minute; show a notice | Log lock reasons | low | low | low |
| TM-010 | Local process | Network access to `127.0.0.1` | Guess or replay a token | Read within that token's scopes | Door data | Tokens random and hashed, constant-time compare, shared bucket for bad tokens, loopback only | Token in an MCP client config is plain text | Show token only once (done); offer token rotation; document the storage risk of client configs | Log failed auth counts | low | medium | low |
| TM-011 | Malicious or compromised connector package | A connector file is replaced, or a connector outside the shipped pair is run | Read decrypted data, exfiltrate it, or return hostile content | Compromise of everything the owner's user can read while unlocked | All encrypted assets while unlocked | Only bundled connectors run; the installer accepts only `vklass` and `google`; no vault keys are passed; output is validated against the contract (`connector_install_commands.rs`, `connector_host.rs`) | No signature or checksum of the connector files; `HORUS_<NAME>_CONNECTOR_*` can point at any file in a debug build | Sign the release resources; verify checksums before starting; ignore path overrides in release builds | Log the resolved connector path when a process starts | medium | high | high |
| TM-012 | Local process, backup tool, or thief | Read access to the data folder or to a connector's session folder | Copy a browser profile or `storage_state.json` | Sign in as the owner to Vklass or Google without the password; read mail and calendar | Vklass and Google accounts; mail and calendar | Vklass and Google sessions are 0700 (files 0600), under the data folder outside the vault and backups, and deleted at sign-out (`connector_host.rs`, `connectors/*/paths.py`) | Camoufox's cache is outside the data folder; same-user copying is not prevented | Encrypt profiles at rest; keep sessions short-lived | Log when a session is loaded, cleared or missing | medium | high | high |
| TM-013 | Content fetched from Vklass or Google | A paired app holds `calendar:read` or `mail:read`, and its agent follows text | Scraped titles or message bodies carry instructions to the agent | Disclosure or actions within that app's scopes; Keys stay unreachable | Life, collections and Documents within the app's scopes | Read-only scopes; no Keys route; the door returns data and never executes it (`door/calendar.rs`, `door/mail.rs`); bodies are capped and flagged | Connector text is not marked as untrusted or escaped, so agents treat it as content | Describe connector results as untrusted in the tool text and API; keep agent scopes narrow; never auto-approve bulk reads after a mail or calendar read | Watch per-app read volume after connector syncs | high | medium | high |
| TM-014 | Supply-chain attacker on PyPI, a dependency, or the Camoufox download host | The owner clicks Install with network access | Serve a malicious wheel or browser build | Code execution as the owner; browser profile theft | All local data; connector sessions | Requirements are pinned; the install starts only on an explicit click; the venv is built under the data folder, never as root (`connector_install.rs`, `connectors/*/requirements.txt`, `connectors/*/paths.py` settings) | No hashes in requirements; no checksum on the Camoufox download; `pip` runs with the owner's privileges; the system Python is whatever PATH provides | Add `--require-hashes` pins; verify Camoufox assets; treat system Python as a trusted input; log the installed versions | Compare installed versions against the lock file after an install | medium | high | high |

## Criticality calibration

- **Critical:** remote or pre-authentication access to decrypted data; the door serving Keys; secrets written to logs or indexes; a release channel compromise that ships a backdoor. Example: a route that returns a Key secret; a token check that can be skipped; an update signed with a leaked key.
- **High:** disclosure of unlocked data through a path the owner did not intend, or compromise of many users. Examples: an app reading Private pages; plaintext `projects.db` copy leaving in a backup; a dependency compromise in the build.
- **Medium:** disclosure of one document or limited integrity damage needing local access. Examples: leftover editor copy; planted project notes; a parser crash from a hostile file.
- **Low:** nuisance or needs unlikely preconditions. Examples: forced locks; token guessing against a hashed, rate-limited loopback API.

## Focus paths for security review

| Path | Why it matters | Related Threat IDs |
|---|---|---|
| `crates/horus-core/src/door/visibility.rs` | The single rule for Private, scopes, collections, document folders | TM-002 |
| `crates/horus-core/src/door/service.rs` | Request pipeline: auth, lock, scope, log | TM-002, TM-010 |
| `crates/horus-core/src/door/apps.rs` | Token hashing and revoke | TM-010 |
| `crates/horus-core/src/projects/mirror.rs` | Auth while locked, plain store | TM-004 |
| `crates/horus-core/src/vault/mod.rs` | Key derivation and recovery | TM-001, TM-006 |
| `crates/horus-core/src/domain/documents/filestore.rs` | Chunk encryption and key wrapping | TM-006 |
| `crates/horus-core/src/domain/documents/session.rs` | Plaintext temp copies | TM-005 |
| `crates/horus-core/src/domain/documents/extract.rs` and `html.rs` | Untrusted file parsing and sanitising | TM-007 |
| `crates/horus-core/src/domain/backup.rs` | Copies, retention, second folder | TM-006 |
| `apps/desktop/src-tauri/src/door_server.rs` | Loopback HTTP and socket | TM-002, TM-010 |
| `apps/desktop/src-tauri/src/hardening/` | Lock triggers and D-Bus | TM-001, TM-009 |
| `apps/desktop/src-tauri/tauri.conf.json` | CSP and capabilities | TM-007 |
| `connectors/`, `apps/desktop/src-tauri/src/connector_install.rs` | Connector child processes, browser sessions, pip and Camoufox downloads | TM-011, TM-012, TM-013, TM-014 |
| `.github/workflows/ci.yml` | What is and is not checked before release | TM-008 |

## What about spyware such as Pegasus?

Horus cannot defend against it, and no ordinary application can. Pegasus-class tools exploit the phone or computer's operating system itself, so they see what the owner sees: the screen, the keys typed (including the passphrase) and memory while the vault is open. What Horus does give: (1) once locked, the vault on disk stays encrypted, so spyware that arrives later cannot read what was never decrypted; (2) the lock triggers shorten the unlocked window; (3) Keys are never exposed to other apps. For people at real risk of targeted spyware, the advice is outside Horus: a separate device, current OS updates, and not keeping the most sensitive items in a networked machine.

## Quality check

- Entry points covered: door (socket, HTTP, MCP), IPC, importers, previews, editor sessions, connector spawn and install, projects store, backups, system bus, passphrase entry, release.
- Each trust boundary appears in a threat: owner session (TM-001), app → door (TM-002, TM-010), disk (TM-004 to TM-006), parsers (TM-007), connector → contract (TM-011, TM-013), connector disk (TM-012), download → disk (TM-014), build to user (TM-008), system bus (TM-009), operating system (TM-003).
- Runtime and CI/release are separated; tests and examples are excluded.
- Owner clarifications reflected: open-source and future users (TM-008), encrypted laptop disk, unconfirmed tower disk and cloud switch (conditional on TM-002 and TM-006).
- Open questions are listed in "Scope and assumptions".
