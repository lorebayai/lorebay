# Profile

The Profile screen's states and their Storybook stories. [Accounts screens](../overview.md) explains the marks they use.

## Settings, Profile

Elena Ortiz's photo and name lead the Profile tray. Edit on name, username
and email opens the question sheet with that single field (two equal buttons:
Cancel and Save / Send link / Send links); Time zone opens the same 460px edit
sheet with Cancel and Save. A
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
- Photo sending
- Photo sending on a phone
- Photo connection failure
- Photo connection failure on a phone
- Photo too big
- Photo save failed
- Photo save failed on a phone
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
│          │ Webhooks           │   (Name, Username, Email or Time zone open the 460px sheet)      │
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

The account face sits beside “Delete your account?” The counts for erased
spaces, canceled tasks and stopped agents open their names in place. Export
remains available when personal spaces will be erased. Takeover faces and
any new private access follow the counts. The gray line reads “Past work
stays. Profile, sign-ins and tokens end.” The button says what to type until
the account’s email or username matches. On a phone the main action sits
above Cancel.

A waiting box for one organization opens its Members page to choose an
owner. Multiple organizations each have a reason and action. An organization
with only this member links to its settings for deletion. The links open in
new tabs and the box refreshes on return. When the final blocker is settled,
the same box shows the new confirmation facts and an empty field.

Storybook: Delete your account · Delete your account on a phone · Delete your
account, opened · Delete your account, opened on a phone · Delete your account
with one agent · Delete your account with one agent on a phone · Delete your
account with many effects · Delete your account with many effects on a phone ·
Delete your account sign-in on a phone · Held back by the server's rule ·
Held back by the server's rule on a phone.

## Delete your account from the CLI

The standalone step-up page uses the focused page frame outside the app
shell with a 560px reading column. It names the asking terminal above the
question when a name is available. It uses the same loss figures, takeover
faces, private access band, export link and typed confirmation as Settings.
Cancel returns to the safe return path or Profile. Confirmation requires a
fresh sign-in and returns here before finishing at Account deleted. A server
refusal has no confirm action. Unknown, lapsed and other-account links show
the generic not-found page.

Storybook: Delete your account from the CLI · Delete your account from the
CLI on a phone · CLI deletion with one agent · CLI deletion with one agent on
a phone · CLI deletion with many effects · CLI deletion with many effects on
a phone · CLI deletion, typed mismatch · CLI deletion, typed mismatch on a
phone · CLI deletion, held back by the server's rule · CLI deletion, held
back by the server's rule on a phone · CLI deletion, fresh sign-in interrupted ·
CLI deletion, fresh sign-in interrupted on a phone.
