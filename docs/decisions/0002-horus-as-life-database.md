# 0002: Horus is the database of my life that other apps read

Date: 14 November 2026. Status: accepted. Decided by the owner in a grilling session on the roadmap.

## Context

Horus started as a private workspace: notes, projects, calendar, all encrypted and closed to every other program. The owner's actual goal is bigger: Horus should be **the one place where all information about his life is compiled**, and his other projects (apps, agents, a future RAG) should read from it. That turns Horus from an app into a personal data platform, which changes the data model, the security model and the order of work.

## Decisions

| Question | Decision |
|---|---|
| Can data leave the computer? | **Local by default.** Each connected app has a switch "may send to the cloud", off unless the owner turns it on. Private pages never leave, whatever the switch says |
| How do other apps reach the data? | **Both doors:** Horus is an **MCP server** (for AI tools and agents) and has a **local HTTP API** (for ordinary apps). One core, one permission system behind both |
| When can apps read? | **Only while the vault is unlocked.** Locked means every request is refused. No unencrypted mirror |
| Can apps write? | **Yes, into an Inbox** the owner reviews. Every item records which app wrote it. Apps never edit existing data directly |
| What data? | Notes, projects, calendar, plus **tasks and goals, people, journal and health, money, reading and media** |
| How is it structured? | **Collections with typed fields** (Notion-style databases). Each entry is also a page you can write in. Calendar events and tasks are collections too |
| Who sees what? | **Scopes per app** (sections, collections, tags, page subtrees) plus a **Private** mark on any page or subtree that no app ever sees |
| Sensitive defaults | **Journal, Health, Money and People start Private** until shared with a specific app on purpose |
| Semantic search (RAG) | **Horus computes embeddings locally** with a small model, stores them encrypted in the vault, and offers `semantic_search` through MCP and HTTP. Apps don't copy the data to index it |
| Where do the other apps run? | **This computer** for now. No network exposure. A remote door comes with sync, later |
| App identity | **Pairing with a token**: the owner adds an app in Horus, chooses its scopes and cloud switch, gets a token shown once, and can revoke it |
| Audit | **Access log** in the vault: which app, when, what kind and how much data; cloud-allowed apps highlighted |
| Data contract | **Versioned and documented** (`/v1`), like the connector contract. Breaking changes only in a new version, old one kept for a while |
| Audience | **The owner first**, maybe public later. Release work shrinks to what one person needs |
| First imports | **Obsidian/Markdown, Google (Calendar, Contacts, Classroom, Sheets) through connectors, CSV files** |
| Next work | **Data core first**: collections, then the access layer, then the Organizer built on collections |

## Consequences

- **The threat model changes.** "Nothing readable outside Horus" becomes "nothing readable outside Horus except by an app the owner paired, within its scopes, while unlocked". Anything an app reads is out of Horus's control once read: a cloud-allowed app can send it anywhere. The written threat model (roadmap 6.8) must state this plainly.
- **Any process on the computer can reach localhost.** Pairing tokens are the only gate, so tokens are stored hashed, compared in constant time, scoped, revocable and rate-limited. The HTTP API binds to `127.0.0.1` only, and MCP is reached through a small helper binary that carries the token.
- **Pages become data, not just documents.** Today page bodies are Yjs blobs only Horus can read. The API must serve them as Markdown and plain text, and collections must have a schema other apps can rely on.
- **Embeddings are as sensitive as the text.** They are stored encrypted in the vault, and they are rebuilt when the text changes, like the search index.
- **The Organizer is built on collections.** The planned `events` table becomes the built-in Events collection, so the calendar, other apps and the RAG share one model.
- **Sync matters more later.** Once phones or a server need the data, the paired-device work of the sync milestone doubles as the remote door.

## Not decided yet

- ~~Which local embedding model, and whether it runs inside Horus (Rust, e.g. ONNX) or through a local runner such as Ollama.~~ Resolved by [0003](0003-local-embeddings.md): bge-small-en-v1.5 runs inside Horus through ONNX; a deterministic fake is used in tests.
- ~~Whether the HTTP API needs to stream changes (webhooks or server-sent events) for apps that react to new data.~~ Resolved for now by slice 1.20: `changes_since(cursor)` gives a paginated change feed, and a reader syncs by polling it and calling `get_page` for the ids it wants. Live push remains open if polling ever proves too slow.
- How far collection views go (table, board, calendar, gallery) in the first version.

## Amendment, 14 November 2026: the five-feature map

Decided by the owner from a feature diagram the same day. Where this conflicts with the tables above, the amendment wins.

- Horus has five features: **Life, Projects, Keys, Calendar, Documents**.
- **Projects are not encrypted.** AI agents read and write them constantly, so they move to a plain `projects.db` next to the vault. Projects are readable and writable through the door **whenever Horus runs, even while locked**. This is the one exception to "only while unlocked" and "no unencrypted mirror".
- **Keys** is a new section for passwords and API keys. It has **no door**: no app can ever read it. ("Vault" keeps meaning the encrypted database.)
- **Documents** stores original files encrypted, previews them and exports the original. Apps may read extracted text while unlocked.
- **Vklass**: calendar link with change detection in Horus; never log in to Vklass (`docs/research/vklass.md`).
- **Order**: Life with the door, then Projects, Keys, Calendar, Documents. Collections are part of Life and come before the Calendar, so events are a collection.
