# Profile

The Profile screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use.

## Settings, Profile

Elena Ortiz's photo and name lead the Profile tray. Edit on name, username
and email opens the question sheet with that single field (two equal buttons:
Cancel and Save / Send link / Send links); Time zone still edits inline. A
link goes to the new address to confirm, and the current email stays on the
row until the change is confirmed. Where the account store's platform links
both addresses, a link goes to each, and the row shows the first one confirmed
until the other is. An expired link's line names the address it went to and
says to edit the email to send a new one. On a computer, the area rail keeps
the settings sidebar beside the page. On a phone, Back in the page header
opens the Me index.

The settings sidebar lists Profile, Sign-in & security, Notifications and
Appearance, then the entries the server adds, then Developer last, with
Tokens, Webhooks, API reference and Plugin commands; each shows only where
its surface is released. On a phone the header shows the photo and name on one
line with Change photo and Edit below, start-aligned and wrapping. Export my
spaces and Delete account show at the bottom of Profile on every device. If the
server's own rule holds the deletion back, Profile shows its refusal in the
server's own words, and nothing is deleted. A refused export download opens
Profile with a notice above the tray saying the export doesn't exist or isn't
the reader's, the same for both. The reader's own expired or voided export says which it is there, and to start a
new one in the settings of the organization or space it was for; when its space
was deleted, it says only that the export was voided because its space was
deleted.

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
- A deleted space's voided export link
- A deleted space's voided export link on a phone
- Me on a phone

```text
┌──────────┬───────────────────────────────────────────────────────────────────────────────────────┐
│          ├────────────────────┬──────────────────────────────────────────────────────────────────┤
│ Acme ▾   │ Settings           │                                                                  │
│ Home     │ Profile          ◀ │                         Profile                                  │
│ Search   │ Sign-in & security │   ┌──────────────────────────────────────────────────────────┐   │
│ Inbox 3  │ Notifications      │   │ Photo       (M)                                  Change  │   │
│ Feed     │ Appearance         │   │ Name        Maya Chen                              Edit  │   │
│ Spaces • │ ‹settingsNavItems› │   │ Username    lorebay.example.com/maya               Edit  │   │
│ Agents   │                    │   │ Email       maya@acme.example                      Edit  │   │
│          │ DEVELOPER          │   │ Time zone   Europe/Berlin                          Edit  │   │
│          │ Tokens             │   └──────────────────────────────────────────────────────────┘   │
│          │ Webhooks           │   (Edit on Name, Username or Email opens the 460px sheet)        │
│          │ API reference ›    │   ┌──────────────────────────────────────────────────────────┐   │
│ (M) Maya │ Plugin commands ›  │   │ My data     Your personal spaces                 Export  │   │
│          │                    │   │ Account                                          Delete  │   │
│          │                    │   └──────────────────────────────────────────────────────────┘   │
└──────────┴────────────────────┴──────────────────────────────────────────────────────────────────┘
```

On a phone, Profile shows the centered avatar (and `Change photo` only when
photo saving is offered), Card 1 with whole-row tappable Name, Username and
Email rows (56 px, value under label, trailing chevron), and a `⋯` menu for
Time zone, Export and Delete. No desktop breadcrumb is shown above the 640 px
centered column.

‹settingsNavItems› = the slot for the entries the server adds. (M) = you.

## Delete your account

The dialog groups counted losses in the person's own namespace, what stops in
each org and the work that stays there as a former member's. Export my spaces
opens the export of the person's own namespace. The person types their current
email to confirm and signs in again if their last sign-in isn't fresh by the
server's rule. On a phone Delete your account is full screen, and its fresh
sign-in page is enabled on a phone.

Storybook: Delete your account · Held back by the server's rule.

Phone stories: Delete your account on a phone · Delete your account sign-in on
a phone · Held back by the server's rule on a phone.

## Delete your account from the CLI

The standalone step-up page uses the focused page frame outside the app shell.
It shows the same counted losses, organization effects, server lines, Export my
spaces link and typed confirmation as Delete your account. The confirmation
requires a fresh sign-in and returns to this page before deletion finishes at
Account deleted. A server refusal is shown in its own words, with no confirm
action. Unknown, lapsed and other-account links show the generic not-found page.

States: Preview · Typed mismatch · Held back by the server's rule · Fresh
sign-in interrupted. Each state has a computer and phone story, in light and
dark. On a phone the focused page fills the screen.
