# Profile

The Profile screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use.

## Settings, Profile

Elena Ortiz's photo and name lead the Profile tray. Edit opens one field
at a time. A link goes to the new address to confirm, and the current email
stays on the row until the change is confirmed. Where the account store's
platform links both addresses, a link goes to each, and the row shows the
first one confirmed until the other is. An expired link's line names the
address it went to and says to edit the email to send a new one. On a
computer, the area rail keeps the settings sidebar beside the page. On a
phone, Back in the page header opens the Me index.

The settings sidebar lists Profile, Sign-in & security, Notifications and
Appearance, then the entries the server adds, then Developer last, with
Tokens, Webhooks, API reference and Plugin commands; each shows only where
its surface is released. On a phone the header shows the photo and name on one
line with Change photo and Edit below, start-aligned and wrapping. Export my
spaces and Delete account show at the bottom of Profile on every device. If the
server's own rule holds the deletion back, Profile shows its refusal in the
server's own words, and nothing is deleted. A refused export download opens
Profile with a notice above the tray saying the export doesn't exist or isn't
the reader's, the same for both. The reader's own expired or voided export says
which it is there, and to start a new one in the settings of the organization or
space it was for.

Stories in Storybook

- Profile, two sections
- Profile, two sections on a phone
- Profile, every section
- Profile, every section on a phone
- Editing a name
- Editing a name on a phone
- One email confirmed
- One email confirmed on a phone
- An export download was refused
- An export download was refused on a phone
- An expired export's link
- An expired export's link on a phone
- A voided export's link
- A voided export's link on a phone
- Me on a phone

```text
┌──────────┬───────────────────────────────────────────────────────────────────────────────────────┐
│ Acme ▾   │ Settings › Profile                                                                    │
│          ├────────────────────┬──────────────────────────────────────────────────────────────────┤
│ Home     │ Settings           │                                                                  │
│ Search   │ Profile          ◀ │ Profile                                                          │
│ Inbox 3  │ Sign-in & security │ Photo       (M)  [ Change ]                                      │
│ Feed     │ Notifications      │ Name        [ Maya Chen                      ]                   │
│ Spaces • │ Appearance         │ Username    lorebay.example.com/[ maya ]                         │
│ Agents   │ ‹settingsNavItems› │             Old links keep working, and nobody else can take the │
│          │                    │             old username. Your tokens, webhooks, and agents keep │
│          │                    │             working.                                             │
│          │ DEVELOPER          │ Email       maya@acme.example   [ Change ]                       │
│          │ Tokens             │             A link goes to the new address to confirm.           │
│          │ Webhooks           │ Time zone   [ Europe/Berlin ▾ ]  for due times and emails        │
│          │ API reference ›    │ ──────────────────────────────────────────────────────────────── │
│          │ Plugin commands ›  │ Export my spaces ›                                               │
│          │                    │ DELETE ACCOUNT                                                   │
│          │                    │ the server's refusal, in its words                               │
│ (M) Maya │                    │ [ Delete my account… ]                                           │
└──────────┴────────────────────┴──────────────────────────────────────────────────────────────────┘
```

‹settingsNavItems› = the slot for the entries the server adds. (M) = you.

## Delete your account

The 560px dialog asks "Delete your account?" with one sentence explaining that
access stops now while personal data is deleted later and cannot be undone.
At most three summary rows stay visible above the closed "See what changes"
disclosure: non-zero personal data (omitted at top when all personal counts
are zero), org Private spaces where a newly promoted Owner gains read access
(naming who can read it), and org passing goals (or canceled tasks / passing
requests). Server refusals, organization Members links, and required server
lines always stay visible outside the disclosure. Inside "See what changes",
personal counts are labeled as personal goals and personal files with "Export
my spaces ›", followed by each org's stopped work, passing owners (marking
each gaining Owner), passing goals, and passing requests. The person types
their email or username (matching their account store) to confirm and signs
in again if their last sign-in isn't fresh. Equal-width "Cancel" and "Delete
account" buttons sit at the bottom. On a phone below 600px, the dialog opens
as a bottom sheet with a handle and no close ×, one short sentence naming
private-space read access when present, typed confirmation, "Delete account"
(48px) above "Cancel", and a quiet "See what changes ›" trigger below that
opens a second bottom sheet with "Back" and the full breakdown.

Storybook: Delete your account · Held back by the server's rule.

Phone stories: Delete your account on a phone · Delete your account sign-in on
a phone · Held back by the server's rule on a phone.

## Delete your account from the CLI

The standalone step-up page uses the focused page frame outside the app shell
with a 560px reading column. It uses the same summary rows, always-visible
server refusals and server lines, closed "See what changes" disclosure,
Export my spaces link, and email-or-username typed confirmation as Delete your
account, with equal-width "Cancel" (returning to the safe return path or
Profile) and "Delete account" buttons. The confirmation requires a fresh
sign-in and returns to this page before deletion finishes at Account deleted.
A server refusal is shown in its own words, with no confirm action. Unknown,
lapsed and other-account links show the generic not-found page.

States: Preview · Typed mismatch · Held back by the server's rule · Fresh
sign-in interrupted. Each state has a computer and phone story, in light and
dark.
