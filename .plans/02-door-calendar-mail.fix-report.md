Done. Step 7 only — updated the two docs to match the existing style:

- **`docs/API.md`**: added `calendar:read` and `mail:read` to the scope table (plus the hidden-source rule), new **Calendar** (`list_events`) and **Mail** (`list_mail`) sections with schemas, examples, limits and field semantics, the two friendly routes in the route table, and adjusted the closing rules to include calendar/mail.
- **`docs/THREAT_MODEL.md`**: added the paragraph stating events and mail leave the vault only through those two tools, only with the scope, never from hidden sources, with bodies capped and calls logged; also corrected the scope lines that still described calendar/connectors as out of scope.

No code or other files touched.
