# Add people to your team

**Applies to:** Lorebay Cloud and self-hosted.

Add a teammate to a space, or bring someone new into your organization.

## What you need

- Owner or Admin in the space (or Contributor when **Settings** → **Who adds
  people** is **Contributors too**, adding as Contributor or Viewer).
- Organization Owner or Admin to bring someone new into the organization.

## Steps

1. Open the space and choose **Members** in the sidebar.
2. Choose **Add people**.
3. Type their name in **Find a person** (**Name or email address** on Lorebay
   Cloud) and pick them when they appear.
4. Pick **Role in `<space>`** and choose **Add**.

   ![Add people dialog showing Name or email address, a matched organization
   member already in the organization, Role in the space, and
   Add](../../images/use/add-people-dialog.png)

To bring someone new into your organization, check the address in your browser:
**lorebay.ai** is Lorebay Cloud; any other address is a company or self-hosted
server.

## On Lorebay Cloud (lorebay.ai)

5. In **Add people**, type their email address in **Name or email address**.
   Lorebay shows `<email> will get an email with a link to <space>.` and their
   Space role sentence (such as `They can read, write and use their agents
   here.`); choose **Change** to open **Role in `<space>`**.
6. Choose **Invite**. New invitations join the organization as **Member**.

To invite several people at once or pick another organization role, open
organization **Members** → **Invite people** (**Emails**, separated by commas
or new lines; **Role**; **Send 1 invitation** / **Send `<N>` invitations**, or
**Continue to sign in** for an **Owner**). Manage waiting invitations on the
**Invited** tab with **Send again**, **Copy link**, or **Withdraw invitation…**.

Organization Owners invite to any role; Admins invite to **Admin**, **Member**,
and **Viewer**. If you aren't an organization Owner or Admin, Lorebay shows
`Only <org>'s owners and admins can invite someone new.` (and `Ask <names>.`
when named), **Copy a message**, and—for space Owners or Admins—**Ask an admin
to invite** (Contributors see **Copy a message** only).

## On a company or self-hosted server

With database accounts, an organization admin adds the person first, then you
add them to the space with steps 1–4. If the server uses a users file, ask your
server operator to add the account there instead.

### Do it by hand

```bash
lorebay person add 'Lee Park' --username lee
```

Requires database accounts. Pass the printed setup link to them yourself so they
can set a password.

## What you see now

- Adding a member shows `<person> was added to <space>.` and lists them under
  **Members**.
- Inviting by email on Lorebay Cloud shows `Invitation sent to <email>. It
  works until <time>.`
- `lorebay person add` prints `Lee Park is in <org>.`, a setup link, and
  `Pass it to Lee Park yourself.`

For what each role allows, see [What each role may do](roles.md).

## If it doesn't work

- **`<name>` is not in `<org>`.** (self-hosted): That person isn't in your
  organization yet. With database accounts, ask an organization admin to add
  them with `lorebay person add` (or ask your server operator to add them to
  the users file), then add them to the space.
- **Nobody in `<org>` is called `<name>`. To invite someone new, type their
  email address.** (Lorebay Cloud): Enter their full email address instead of
  their name to send an invitation.
- **Check this email address.** (Lorebay Cloud): The address isn't a valid
  email format. Fix any typo and try again.
- **`<email>` already has an invitation … No new email was sent.** (Lorebay
  Cloud): That address already received an invitation recently; Lorebay updated
  it without emailing again. Open your organization's **Members** → **Invited**
  tab to **Copy link** or **Send again** once allowed.
- **Lorebay refuses the invitation with a limit** (Lorebay Cloud): Your
  organization can't take more people right now. Ask an organization Owner,
  then send the same invitation again.
