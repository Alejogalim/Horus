# Getting Vklass information into Horus, legitimately

Date: 2026-11-14. Research only; nothing in the repository was changed.

## Summary

- Vklass offers students two official outputs: the **schedule subscription (ICS)** and the **Vklass app's push notifications**. Schools also send **email** through Vklass, but it is not confirmed which events email a *student*.
- The ICS feed gives lessons, tests and homework. It does not give messages, news, grades or absence. It has no cancellation flag (community report).
- Push from the Vklass app is the only official channel that covers "Inställd lektion", new messages, news, group comments and new tests/assignments. Reading it means mirroring the phone's notifications to the desktop.
- There is no Vklass API for students or third parties. Vklass *consumes* SS12000 data from school systems; it does not publish it.
- Recommendation: build ICS polling with change detection in Horus first. Then add an email route if the student's school really emails Vklass events. Treat phone-notification mirroring as an optional, Android-only experiment.

## What Vklass itself offers (facts)

| Channel | What it carries | Source |
|---|---|---|
| Schedule subscription (ICS) | "hela ditt lektionsschema alla prov/uppgifter och andra kalenderhändelser", 5 days back, 31 days ahead | [Vklass support: Schema](https://support.vklass.se/knowledge-base/schema-lektionsschema-i-vklass/) |
| App push notifications | Inställd lektion, Nytt meddelande, Ny publicerad nyhet, Ny kommentar i en grupp, Nytt prov/uppgift/läxa | [Vklass support: Appen för elever](https://support.vklass.se/knowledge-base/appen-for-elever/) |
| Email from Vklass | Sent from `noreply@`, `skola@`, `veckobrev@`, `ledighetsansokan@vklassmail.com`. Confirmed for guardians: weekly reports, news "som går ut per mail", leave requests, absence reports | [Vklass support: Vanliga frågor](https://support.vklass.se/knowledge-base/vanliga-fragor/), [Ledighetsansökan V2](https://support.vklass.se/knowledge-base/ledighetsansokan-v2/) |
| Teacher email/SMS ("Kommunikation") | Real emails from teachers to students and guardians of a group, not stored in Vklass | [Vklass support: Skicka e-post och SMS](https://support.vklass.se/knowledge-base/skicka-e-post-och-sms-via-klass-kurs-amne/) |
| In-app messages | Stay inside Vklass ("stannar inom Vklass"); alert is the app push | [Göteborg Vklass guide](https://vklass.grundskola.goteborg.se/v%C3%A5rdnadshavare/kontakta-skolan), [Vklass nya meddelandefunktion](https://support.vklass.se/knowledge-base/vklass-nya-meddelandefunktion-vardnadshavare/) |
| SS12000 | Vklass *reads* organisations, persons, groups, activities, duties, studyPlans from the school admin system. No outbound API is described | [Vklass support: Standarden SS12000](https://support.vklass.se/knowledge-base/standarden-ss12000/) |

Not found anywhere: a per-event email setting for students, a public API, or a statement that the ICS feed marks cancelled lessons.

---

## Option 1: Poll the Vklass ICS feed and detect changes in Horus

- **Data:** lessons (with `includeLectures=true`), tests, homework, other calendar events. No messages, news, grades or absence. No attachments.
- **How it works:** the existing `ical` connector fetches `https://cal.vklass.se/<id>.ics?includeLectures=true` on each sync. Horus compares the new set of events with the stored set and raises a reminder for each added, moved or removed lesson (see "Detecting changes" below).
- **Latency:** as often as Horus polls (every 15–60 minutes is polite) while Horus runs. The real limit is upstream: lessons come from the school's scheduling system (IST, Skola24, Untis, TimeEdit), which Vklass imports on a schedule, typically daily. Göteborg's FAQ says a lesson deleted in Vklass "dyker upp igen nästa dag efter synkningen". Karlshamn warns of "up to a day" delay, but that guide is about Google Calendar's own subscription refresh, which Horus avoids by fetching directly. Expect hours, not minutes.
- **Setup:** student copies the link once from Schema → Prenumerera (in some schools via "gamla gränssnittet"). No school approval.
- **Security/privacy:** one secret in the vault: the feed URL. Anyone with it can read the schedule. No login, no password.
- **Legal/ToS:** official, documented feature. Lowest risk. Poll at a modest rate and use conditional GET (`If-None-Match` / `If-Modified-Since`) if the server supports it.
- **Contract fit:** fits as is. Change detection belongs in Horus core, not the connector (connectors are stateless). Small optional additions are useful: an event `status` (`confirmed` | `cancelled`) so a source that does send `STATUS:CANCELLED` keeps the event visible as cancelled instead of deleting it, and an optional `sequence`.
- **Confidence:** high for the data list (Vklass docs). Medium for the cancellation behaviour (one community project).
- **Sources:** [Vklass: Schema](https://support.vklass.se/knowledge-base/schema-lektionsschema-i-vklass/), [Karlshamn: Prenumerera](https://sites.google.com/utb.karlshamn.se/vklassforelever/kalender-och-schema/prenumerera-p%C3%A5-vklass-kalender), [Göteborg Vklass FAQ](https://sites.google.com/educ.goteborg.se/digital-kompetens/gemensamma-verktyg/vklass/vklass-faq), [FredrikL/vklass-ha](https://github.com/FredrikL/vklass-ha).

## Option 2: Read Vklass emails from the student's mailbox

Only worth building if the student's account actually receives Vklass emails for the events they care about. That is unconfirmed for students (open question 2). Teacher emails sent through "Kommunikation" do arrive as normal email.

- **Data:** whatever Vklass and teachers email: possibly news, weekly reports, absence notices, leave-request answers, teacher announcements (cancelled lessons are often sent this way, per [Pedagog Sundbyberg](https://sites.google.com/utb.sundbyberg.se/pedagogsundbyberg/digitala-l%C3%A4rresurser/skola/vklass)). Internal Vklass messages probably not; they alert by push.
- **Latency:** minutes (polling) or seconds (IMAP IDLE / Gmail push), but only while Horus runs. Mails arriving while Horus is closed are picked up at next start.
- **Legal/ToS:** reading your own mailbox is fine. No Vklass ToS issue: Horus never talks to Vklass.
- **Contract fit:** maps onto `list_notifications(since)`. Add an optional notification `category` (`message`, `news`, `absence`, `schedule_change`, `assignment`, `grade`, `other`) and optional `source_url`. Email parsing is fragile (Vklass HTML templates can change); fall back to subject + snippet.

Variants, best first:

### 2a. Forwarding rule to a dedicated mailbox
- The student creates a filter in the school mailbox: `from:(vklassmail.com)` (plus chosen teacher addresses) → forward to a new mailbox used only by Horus.
- Horus holds credentials only for that mailbox, so a leak exposes only school notices. Smallest blast radius.
- Read via IMAP (app password or OAuth, depending on provider) or the provider's API.
- **School approval:** Google Workspace and Microsoft 365 admins often block auto-forwarding outside the domain. Must be checked. Also a privacy question: forwarding school data to a private account may break school policy.

### 2b. Gmail API with a search filter (school uses Google Workspace)
- Query `from:vklassmail.com newer_than:7d`, read with `users.messages.list/get`. Use `users.history.list` for cheap incremental sync.
- Scope `gmail.readonly` is **restricted** (strictest tier). Fine in Testing mode for the student's own account; impossible to ship to others without a restricted-scope verification. `gmail.metadata` is also restricted.
- Horus already plans its own Google sign-in, so this is "one more scope" on the existing refresh token. But that token can now read the whole school mailbox: a large increase in what the vault protects.
- **School approval:** the Workspace admin can block unverified third-party apps (same risk as Classroom).
- Source: [Gmail API scopes](https://developers.google.com/workspace/gmail/api/auth/scopes).

### 2c. Microsoft Graph `Mail.Read` (school uses Microsoft 365)
- Same idea with `$filter` on sender. Delegated `Mail.Read` usually needs admin consent in school tenants. Likely blocked.

### 2d. Plain IMAP to the school mailbox
- Gmail requires OAuth for IMAP (scope `https://mail.google.com/`, full access, worse than 2b) unless app passwords are allowed. Admins can turn IMAP off. Least attractive.

- **Confidence:** medium that the mechanics work; low that Vklass emails students for the useful events.

## Option 3: Mirror the Vklass app's push notifications from the phone

- **Data:** exactly the app's push events: Inställd lektion, Nytt meddelande, Ny publicerad nyhet, Ny kommentar i en grupp, Nytt prov/uppgift/läxa. Only the notification title and short text, not the full message.
- **How it works:** the Vklass app runs on the student's Android phone with push on. KDE Connect (or GSConnect) mirrors phone notifications to the desktop. The desktop side exposes them on D-Bus (interface `org.kde.kdeconnect.device.notifications`, signal for each posted notification, properties `appName`, `title`, `text`). Horus listens, keeps only `appName == Vklass`, and stores them. A custom Android companion app with `NotificationListenerService` is the heavier alternative.
- **Latency:** seconds. The only near-real-time route for cancellations and messages.
- **Setup:** install KDE Connect on phone and desktop, pair them, grant "Notification access" on Android, enable Vklass push. No school approval (beyond the school using the app's push).
- **Limits:** Android only (iOS does not let apps read other apps' notifications). Phone and computer must be paired and reachable (same network). A notification that arrived while Horus was closed is lost unless still on the phone.
- **Security/privacy:** no Vklass credentials at all. But KDE Connect sees all phone notifications; Horus must filter by app name and never store others.
- **Legal/ToS:** the student reads notifications on their own device. Horus never contacts Vklass. Low risk.
- **Contract fit:** poor. The contract is pull-based: a connector is started per sync and keeps nothing. Options: (a) a connector that, at sync time, returns the currently active Vklass notifications over D-Bus (misses dismissed ones), or (b) a long-running listener, which needs a contract change (a "subscribe"/streaming mode or a Horus-native source). Linux-specific as written (KDE Connect exists for Windows/macOS, but the D-Bus route is not verified there).
- **Confidence:** medium. KDE Connect D-Bus details come from its source ([notificationsplugin.h](https://github.com/KDE/kdeconnect-kde/blob/master/plugins/notifications/notificationsplugin.h)) and should be checked with `busctl --user tree org.kde.kdeconnect`.
- **Sources:** [Vklass: Appen för elever](https://support.vklass.se/knowledge-base/appen-for-elever/), [KDE Connect README](https://github.com/KDE/kdeconnect-kde/blob/master/README.md), [KDE UserBase: KDE Connect](https://userbase.kde.org/KDEConnect).

## Option 4: Read the school's scheduling system directly

Vklass gets lessons from a scheduling system. Reading the source can show changes before Vklass imports them.

- **4a. An official ICS from the scheduling system** (TimeEdit and WebUntis offer subscription links; depends on the school's setup). Same mechanics and risk as Option 1. Schedule only.
- **4b. Skola24 public timetable viewer.** Many municipalities publish timetables on `web.skola24.se` without login. Community projects read it through an **undocumented** JSON API (render key, `X-Scope` header). Schedule only, class-level or personal (personal needs a SchemaID). Not behind login, but reverse-engineered and unsupported: medium ToS risk, may break any time. Secret: the SchemaID/selection, if personal.
- **Latency:** as fresh as the scheduler's edits, often same day.
- **Contract fit:** a normal events connector. Fits.
- **Confidence:** low until the school's system is known.
- **Sources:** [nar-slutar-lektionen](https://github.com/balazshevesi/nar-slutar-lektionen), [MMM-Skola24](https://github.com/retroflex/MMM-Skola24), [skola-24-haos-integration](https://github.com/Letalis/skola-24-haos-integration).

## Option 5: SS12000 through the school

- **Data:** in principle groups, persons, activities (lesson series), not messages, news or grades as notices.
- **How:** SS12000 is a server-to-server API between school systems, with organisation-level credentials. Vklass only consumes it. The school would have to give a student an API key to its admin system, which no school will do for one student (GDPR: the API exposes other students' data).
- **Verdict:** not realistic. High setup effort, school approval required, no notification data.
- **Sources:** [Vklass: SS12000](https://support.vklass.se/knowledge-base/standarden-ss12000/), [Skolverket: SS 12000](https://www.skolverket.se/om-skolverket/det-har-gor-skolverket/instruktion-och-uppdrag/sektorsansvar-for-skolvasendets-digitalisering/ss-12000---en-teknisk-standard-for-informationsutbyte-i-skolan).

## Option 6: Ask the school or Vklass

- Ask the school to enable email copies of messages/news for students, or to announce cancellations by email as well as in Vklass. Ask Vklass (via the school) whether the ICS feed could carry `STATUS:CANCELLED`.
- Zero risk, slow, uncertain. Worth one email.

## Option 7: Manual capture

- A quick "add / mark cancelled" action in Horus, or sharing a notification's text to Horus. Always works, needs the student's effort. Good fallback.

## Excluded

- **Scraping with a copied session cookie** (as [fatuuse/ha-vklass](https://github.com/fatuuse/ha-vklass) does), **headless browser login**, **storing the school password or BankID automation**. These read pages behind login without permission, are fragile, and are ruled out by `connectors/README.md`. FredrikL/vklass-ha dropped its password login because Vklass's bot check blocks it ([PR #1](https://github.com/FredrikL/vklass-ha/pull/1)).

---

## Detecting "added / moved / cancelled" from repeated ICS syncs

### What the standard offers (RFC 5545)
- `UID` identifies an event. With recurring events, `UID` + `RECURRENCE-ID` identifies one occurrence.
- `SEQUENCE` increases when the organiser makes a significant change (time, place).
- `STATUS:CANCELLED` marks a cancelled event or occurrence. `EXDATE` removes an occurrence from a series.
- `LAST-MODIFIED` / `DTSTAMP` hint at changes; `DTSTAMP` is often just "now" and useless for diffing.

### What Vklass actually sends (as far as known)
- No cancellation flag: the community integration reads `STATUS:CANCELLED` but reports that Vklass never sets it ([FredrikL/vklass-ha](https://github.com/FredrikL/vklass-ha)).
- It is **unknown** whether a cancelled lesson then disappears from the feed or stays unchanged. The app's "Inställd lektion" push shows Vklass knows about cancellations internally. Göteborg's FAQ suggests lesson existence is driven by the source scheduling system. So a cancellation made in the scheduler probably removes the lesson; a cancellation marked only in Vklass might not show in the feed at all.
- It is **unknown** whether lesson UIDs stay stable across a schedule re-import.
- This must be tested (see open questions).

### Algorithm for Horus core
Run it at the moment Horus already replaces stored events inside `covered`.

1. **Key:** `external_id` (= `UID`, plus `RECURRENCE-ID` when present). The connector already must keep this stable.
2. **Added:** key in new set, not in old. Suppress the alert when the event simply entered the window (its start is within ~1 day of `covered.to`, or the previous sync's `covered.to` was before its start). Otherwise: "New lesson / new test".
3. **Removed:** key in old set, not in new, and the event lies inside both the old and new `covered` windows. Report "Lesson cancelled or removed". Ignore events that slid out of the 5-days-back edge.
4. **Moved/changed:** same key, different `start`, `end` or `location` (or higher `SEQUENCE`). Report "Lesson moved: 10:15 → 13:00, room B204".
5. **Cancelled (explicit):** `STATUS:CANCELLED` present. Keep the event, mark it cancelled, alert once. Needs the optional `status` field in the contract.
6. **Fallback matching when UIDs are not stable:** for a removed + added pair on the same day with the same title/course code, treat it as "moved", not as two alerts.
7. **Bulk-change guard:** if more than, say, 30% of events in the window changed at once, show one "Schedule re-imported" notice instead of dozens of alerts.
8. **Debounce removals (optional):** require a lesson to be missing in two consecutive syncs before alerting, to survive a half-broken feed. Costs one poll interval of latency.
9. **Feed failures:** an HTTP error or empty/invalid feed is not "everything was cancelled". Keep the last good data (the contract already says this) and never diff against an empty set.
10. **Reminder timing:** reminders only fire while Horus runs. On start-up, show changes found since the last run in one summary.

---

## Ranked recommendation

1. **ICS feed polling + change detection in Horus (Option 1).** Official, no credentials beyond the link, fits the contract. Add optional `status` and `sequence` to events. Build now.
2. **Vklass emails via a forwarding rule to a dedicated mailbox (Option 2a)**, or Gmail API with `from:vklassmail.com` (2b) if forwarding is blocked. Only after confirming the student receives useful Vklass emails. Add an optional notification `category`.
3. **Phone push mirroring via KDE Connect (Option 3).** The only fast route for cancelled lessons and new messages. Android only, needs a contract change for a long-running listener. Prototype later as an optional extra.
4. **The school scheduling system's own official ICS (Option 4a)**, if one exists; it can show changes earlier than Vklass. Skola24's undocumented API (4b) only as a last resort.
5. **Ask the school / Vklass (Option 6)** in parallel: cheap.
6. **Manual capture (Option 7)** as the always-available fallback.
7. Not recommended: SS12000 (Option 5); any login scraping.

## Open questions the student must check with the school

1. Which scheduling system feeds Vklass (Skola24, Untis, TimeEdit, Novaschem)? Does it offer its own subscription link for students?
2. Does Vklass email students (not just guardians) for new messages, news, cancelled lessons or new assignments? Which sender addresses? (Easiest test: search the school mailbox for `vklassmail.com`.)
3. When a lesson is cancelled, does it disappear from the Vklass schedule, show as "Inställd", or stay unchanged? Practical test: save the ICS file daily for two weeks and compare around a known cancellation.
4. How often is the schedule imported into Vklass (nightly, or on every change)?
5. Is the school mailbox Google Workspace or Microsoft 365? Does the admin allow third-party apps (OAuth), IMAP, and auto-forwarding outside the school domain?
6. Is push notification for "Inställd lektion" actually used by the school's teachers, or do they announce cancellations by SMS/email/news instead?
7. Does the school's user policy (Vklass "Användarvillkor för elever och personal" or the school's own version) say anything about third-party tools or forwarding school data to private accounts?
8. If the student is under 18: do guardians get emails (weekly reports, absence) that could be forwarded instead?
