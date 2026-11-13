# Horus connectors

A connector is a small program that fetches data from one outside source (Vklass, Google Calendar, Google Classroom, a Google Sheet) and hands it to Horus in one fixed shape. Horus starts the connector, asks it a few questions, stores the answers in the encrypted vault and shows them in the Organizer.

You can build and test a connector without running Horus at all. The check tool in this folder plays the role of Horus.

## Set up (5 minutes)

You need Node 22.18 or newer and pnpm. From the repository root:

```sh
pnpm install
cd connectors
pnpm check mock
```

The last command starts the fake connector in `src/mock/`, makes every call Horus will make, and should end with `This connector follows the contract.`

## What is here

| Path | What it is |
|---|---|
| `CONTRACT.md` | The rules every connector follows. Read this first. |
| `src/contract.ts` | The same rules as code. The single source of truth. |
| `contract.schema.json` | The same rules as JSON Schema, for a connector not written in TypeScript. |
| `src/connector.ts` | Helper: you write four functions, it turns them into a connector. |
| `src/mock/` | A complete fake connector. Copy it to start a real one. |
| `src/check.ts`, `src/cli.ts` | The check tool. |
| `.secrets/` | Your own links and tokens while developing. Never committed. |

## Write a connector

1. Copy `src/mock/` to `src/<name>/` (for example `src/ical/`).
2. Change `describe` to list what the user must fill in (a link, a token).
3. Make `list_events` fetch the real data and convert it to the event shape.
4. Put your own values in `.secrets/<name>.json`:

   ```json
   { "settings": {}, "secrets": { "feed_url": "https://cal.vklass.se/..." } }
   ```

5. Run `pnpm check <name>` until it passes. Then `pnpm test`, `pnpm lint` and `pnpm typecheck`.

To look at the raw calls in a browser, the MCP Inspector works with any connector: `npx @modelcontextprotocol/inspector node src/<name>/index.ts`.

A connector in another language (Python, Rust) works too, as long as it speaks MCP over stdio and follows `contract.schema.json`. Check it with `pnpm check --config my.json --cmd python3 path/to/connector.py`.

## Three rules that are easy to break

- **Never print to stdout.** stdout is the channel to Horus; one `console.log` corrupts it. Use `console.error`. The linter enforces this.
- **Never write a secret to disk or to a log.** Links and tokens arrive through `configure` and live in memory only. Horus keeps them in the vault.
- **Keep `external_id` stable.** The same lesson must get the same ID on every call, or Horus will duplicate it. Use the source's own ID (the `UID` of a calendar entry, the ID of a Classroom assignment). Never use a counter or a random value.

## What to build, in this order

The research behind this list, with sources, is in [`docs/decisions/0001-connector-sources.md`](../docs/decisions/0001-connector-sources.md).

### 1. `ical`: calendar links (covers Vklass and Google Calendar)

One connector that reads a calendar subscription link (an `.ics` file). No sign-in, no Google project.

- **Vklass:** open the schedule page, choose *Prenumerera på schema*, copy the link. It looks like `webcal://cal.vklass.se/<id>.ics?includeLectures=true` (replace `webcal://` with `https://` to fetch it). It contains lessons, tests and homework.
- **Google Calendar:** calendar settings → *Integrate calendar* → *Secret address in iCal format*. A school account may have this switched off.
- The link is a password: anyone who has it can read the calendar. Declare it as a `secret` field.
- The Vklass feed only covers 5 days back and 31 days ahead. Report that in `covered` so Horus keeps older events instead of deleting them.
- Vklass has no event type field. Guess `kind` from the title: `Prov…` → `exam`, `Läxa…` and `Inlämning…` → `deadline`, a lesson → `class`.
- Tests and homework arrive as all-day entries.
- Use an existing parser (`node-ical` or `ical.js`) and do not write your own: repeating events and time zones are hard to get right.

### 2. `google-sheets`: the IB deadlines sheet

Reads rows from one spreadsheet and turns each row into a `deadline` or `exam` event.

- Agree on fixed columns first, for example: date, subject, type, title. The connector should say clearly which row is wrong when one is.
- Google Sheets API, permission `spreadsheets.readonly`.
- `external_id`: a row number changes when someone inserts a row. Prefer an ID column in the sheet, or build the ID from subject + type + title.

### 3. `google-classroom`: assignments and announcements

- Google Classroom API. Permissions: `classroom.courses.readonly`, `classroom.coursework.me.readonly`, `classroom.announcements.readonly`.
- Assignments with a due date become `deadline` events. Announcements go to `list_notifications`.
- **Test this first:** a school can block outside apps from its Google accounts. Before writing code, try to sign in with the school account (see below). If it is blocked, stop here: Classroom due dates already show up in Google Calendar, so the `ical` connector covers them.

### Not possible: Vklass messages

Vklass has no API for students, and its login page now sits behind bot protection. Do not try to get around it. If messages matter later, the realistic route is Vklass's own email notifications.

## Google sign-in

In the finished app Horus does the Google sign-in once and passes each Google connector a short-lived `access_token` through `configure`. A connector never sees the long-lived token and never runs a sign-in flow itself.

While developing, get a token by hand:

1. Create a Google Cloud project, enable the Sheets and Classroom APIs, and set up the consent screen in *Testing* mode with your accounts as test users.
2. Open the [OAuth 2.0 Playground](https://developers.google.com/oauthplayground), choose the read-only permissions above, sign in, and copy the access token. It lasts one hour.
3. Put it in `.secrets/<name>.json` as `"access_token"`.

Limits of *Testing* mode: at most 100 named users, and every sign-in expires after 7 days. That is fine for the two of us. Releasing Horus to others means passing Google's verification review.
