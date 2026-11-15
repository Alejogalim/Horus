# Backlog

Integrating PR #11 (Vklass and Google connectors, Organizer, Mail) into Horus. Order matters.

1. [x] `01-integrate-connectors-pr.md`: merge, resolve conflicts, rename his Inbox to Mail, renumber migrations to 12 and 13.
2. [ ] Door: `list_events(from, to)` with scope `calendar:read` and a Mail read tool with `mail:read`; Private, locked and log apply; on by default for paired apps (decision: not off by default).
3. [ ] Secrets to Keys: the Vklass password becomes a Keys entry "used by Vklass"; browser sessions move to the data folder (0700), out of backups, deleted at sign-out.
4. [ ] "Experimental" switch in Settings and a status screen when Python or Camoufox is missing; release builds leave browser connectors out until packaged.
5. [ ] Threat model chapter for connectors, README, roadmap and decision docs, and a `pytest` job in CI.

Not planned yet: Windows support for the door socket and sleep lock; official ICS connector as a fallback.
