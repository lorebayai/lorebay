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
its surface is released. Photo and Name are two separate rows in the first
card alongside Username, Email and Time zone; the second card shows My data
(Export) and Account (Delete). If the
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

On a phone, Profile shows the `⋯` menu in the page header (holding Time zone,
Export and Delete) and Card 1 with Photo, Name, Username and Email rows (whole
row tappable when editable, 56 px, value under label, trailing chevron). No
desktop breadcrumb is shown above the 640 px centered column.

‹settingsNavItems› = the slot for the entries the server adds. (M) = you.

## Delete your account

The 560px dialog asks "Delete your account?" with two short sentences at most:
that access ends now and personal data is deleted later for good (plus, once,
that work made in the org stays marked as from a former member when the server
says so), and how many agents stop and tasks are canceled. Below that sits the
shared "Passes on" list (one row per space or goal, lock icon on private
spaces, "can read it now" only for gaining Owners of that space, one row at
most for open requests showing its actual recipient(s)). Server refusals,
organization links, and required server lines stay visible above the field.
An organization with only this member links to Settings and says "Delete this
organization first." The other organizations link to Members. A quiet "Show N more"
button aligned with the list's start edge opens remaining "Passes on" rows and
a second "Also ends" list (one row each, label at start, count at end) and
moves focus to the first newly revealed row. On a phone below 600px, rows stay
one line when both parts fit; only pairs that don't fit wrap the person onto a
second line, and numbers never wrap. The person types their email or username
(matching their account store) to confirm, and pressing Enter confirms when
valid (leaving mismatch and composition guards intact). Equal-width "Cancel"
and "Delete account" buttons sit at the bottom; while empty, the prompt button
is muted. On a phone below 600px, the dialog opens as a bottom sheet with a
handle, no close ×, and stacked full-width 48px actions.

Storybook: Delete your account · Held back by the server's rule.

Phone stories: Delete your account on a phone · Delete your account sign-in on
a phone · Held back by the server's rule on a phone.

## Delete your account from the CLI

The standalone step-up page uses the focused page frame outside the app shell
with a 560px reading column. It uses the same two-sentence lead, shared
"Passes on" and expandable "Also ends" lists (with an `h2` heading under the
page `h1`), always-visible server refusals and server lines, Export my spaces
link inside "Also ends" when personal spaces are non-zero, and
email-or-username typed confirmation as Delete your account, with equal-width
"Cancel" (returning to the safe return path or Profile) and "Delete account"
buttons (muted while the field is empty). The confirmation requires a fresh
sign-in and returns to this page before deletion finishes at Account deleted.
A server refusal uses the same organization links and is shown in the server's
own words, with no confirm action. Unknown,
lapsed and other-account links show the generic not-found page.

States: Preview · Typed mismatch · Held back by the server's rule · Fresh
sign-in interrupted. Each state has a computer and phone story, in light and
dark.
