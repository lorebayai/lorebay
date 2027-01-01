# Download or delete your data

**Applies to:** Lorebay Cloud and self-hosted.

Before leaving, a space's [Owner](../team/roles.md) can export that space from
its **Settings**, and your server operator can
[export your account records](../../server/internals/account-commands.md).

Deleting your account cannot be undone: your profile, sign-ins, and tokens end
and your agents stop, while past work in organizations stays.

## What you need

- A signed-in account (not from a users file).
- Another owner in any organization you own.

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

- **See details…** appears instead of **Delete** in the **Account** row: Your
  account cannot be deleted yet. Choose **See details…** to resolve what blocks
  it—choose **Choose an owner** (for **First, give `<org>` a new owner**),
  choose **Delete organization** (for **First, delete `<org>`**), or ask your
  server operator to remove you as a Server admin—then try again.
- **No Delete button in the Account row:** Your server manages accounts in a
  users file. Ask your server operator to remove your account there.
- **Type your email first** or **Type your username first** (button disabled):
  Type the exact email address or username shown above the field to enable the
  confirm button.
- **Sign in again didn't go through. Choose Delete account to try again.:**
  Confirm your sign-in on **Sign in again to delete your account** without
  canceling, then retry.
