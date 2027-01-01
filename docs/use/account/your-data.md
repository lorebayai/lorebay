# Download or delete your data

**Applies to:** Lorebay Cloud and self-hosted.

Before leaving, a space's [Owner](../team/roles.md) can export that space from
its **Settings**, and your server operator can
[export your account records](../../server/internals/account-commands.md).

Deleting your account cannot be undone: your profile, sign-ins, and tokens end
and your agents stop, while past work in organizations stays.

## What you need

- A signed-in account (not from a users file).
- Not named a Server admin in your server's configuration.

## Steps

1. Open your account menu in the sidebar and choose **Settings** (or
   **Profile**).
2. In the **Account** row at the bottom of **Profile**, choose **Delete**.
3. Read **Delete your account?** to check what ends and what stays.
4. Type your email address in the **Type `<your email>`** field (or your
   username in **Type `<your username>`** if your account has no email).
5. Choose **Delete account** (or **Continue to sign in**). When **Sign in again
   to delete your account** opens, sign in to confirm.

## What you see now

Lorebay deletes your account, signs out this browser, and shows **Your account
is deleted** (noting that what you made stays in your organizations, if you
belonged to any).

## If it doesn't work

- **`<name>` is named a Server admin in this server's configuration; take
  `<name>` out of it first, then delete the account.** (under **See
  details…**): Ask your server operator to take you out of the server's list
  of Server admins, then try again.
- **This change would leave a goal without an eligible owner. Arrange an Owner
  or Admin in the space first.** (under **See details…**): Make another member
  of that space an Owner or Admin, or ask its Owner to, then try again.
- **Your account comes from this server's users file, so it can't be deleted
  here.** (under **See details…**): Ask your server operator to remove your
  account from the users file.
- **Type your email first** or **Type your username first** (button disabled):
  Type the exact email address or username shown above the field to enable the
  confirm button.
- **Sign in again didn't go through. Choose Delete account to try again.:**
  Confirm your sign-in on **Sign in again to delete your account** without
  canceling, then retry.
