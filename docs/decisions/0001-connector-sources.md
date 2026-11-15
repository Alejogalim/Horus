# 0001 - How Horus gets data from Vklass and Google

Date: 2026-11-13. Status: accepted. Closes open questions 1 and 2 in `ARCHITECTURE.md`.

## Decision

1. **Vklass and Google Calendar are read through calendar subscription links (iCalendar), by one `ical` connector.** No sign-in and no scraping.
2. **Google Sheets and Google Classroom are read through Google's official REST APIs with read-only permissions.**
3. **Horus owns the Google sign-in** (desktop OAuth with PKCE and a loopback redirect, refresh token in the vault) and hands connectors a short-lived access token.
4. **Vklass messages are out of scope.** There is no supported way to read them.
5. **Connectors stay local MCP servers over stdio**, as planned. Google's own hosted MCP servers are not used.

## Findings

### Vklass

- Vklass publishes an official schedule subscription in iCalendar format, reached through *Prenumerera* on the schedule page. Per its support site it contains the lesson schedule, tests, assignments and other calendar events, and covers 5 days back and 31 days ahead.
- A community project reports the link has the form `cal.vklass.se/<id>.ics`, takes `includeLectures=true`, needs no login, has no flag for cancelled lessons, and delivers tests and homework as all-day entries. This is third-party information, not Vklass documentation.
- The same project reports that Vklass has no public API and that its login hosts now sit behind an interactive bot check, which had stopped scripted logins by November 2026. Getting around that check is not something Horus will do.
- Consequence: schedule, tests and homework are available; messages and news are not. The 31-day limit is why the contract has a `covered` window.

### Google

- Classroom, Sheets and Calendar each offer read-only permissions. Sheets `spreadsheets.readonly` is classed as *sensitive*; `drive.file` is the non-sensitive alternative but only reaches files the user picks through the app.
- An app in *Testing* status is limited to 100 listed test users, and their authorizations, refresh tokens included, expire 7 days after consent. Removing those limits requires publishing and, for sensitive permissions, verification.
- A Google Workspace (a school) can restrict which outside apps reach its data. Whether our school does is unknown until someone tries; this is the main risk for Classroom.
- For desktop apps Google recommends the loopback redirect (`http://127.0.0.1:<port>`).
- Google Calendar also offers a secret iCalendar address per calendar, which needs no API at all. A Workspace admin may disable it.

### Google's hosted MCP servers

Google runs remote MCP servers for Calendar, Sheets and Classroom. They are in Developer Preview, require joining the preview programme, and are designed for AI agents choosing tools, not for a program that needs the same fields on every sync. Not used; worth another look if they reach general availability.

### Is MCP the right tool here?

Horus calls connectors on a timer and no AI model is involved, so MCP is not strictly required: any way of talking to a child process would do. It is kept because it gives a process boundary (a connector never touches vault keys), lets a connector be written in any language, comes with ready-made tooling (SDKs, the Inspector), and lets the same connectors serve an AI assistant later.

## Not verified

- Nobody on the team has fetched a real Vklass link yet; the feed details above come from Vklass's support page and one community project.
- Whether the school's Google Workspace allows an outside app, and whether it allows the secret calendar address.

## Sources

- Vklass support, schedule subscription: https://support.vklass.se/knowledge-base/schema-lektionsschema-i-vklass/
- Community Vklass integration (feed format, bot protection): https://github.com/FredrikL/vklass-ha and https://github.com/FredrikL/vklass-ha/pull/1
- Classroom permissions: https://developers.google.com/workspace/classroom/guides/auth
- Sheets permissions: https://developers.google.com/workspace/sheets/api/scopes
- Calendar permissions: https://developers.google.com/workspace/calendar/api/auth
- Testing status limits: https://support.google.com/cloud/answer/15549945
- Desktop sign-in: https://developers.google.com/identity/protocols/oauth2/native-app
- Google's hosted MCP servers: https://developers.google.com/workspace/guides/configure-mcp-servers
- MCP TypeScript SDK v2: https://ts.sdk.modelcontextprotocol.io/v2/
