# Your profile and sign-in

**Applies to:** Lorebay Cloud and self-hosted.

Update your profile details, change your password, and sign out other browsers
from **Settings**.

## What you need

- A signed-in Lorebay account.
- To change your password or email: a server that keeps its own accounts (not a
  users file), with outgoing email turned on for email changes.

## Steps

1. Open your account menu in the sidebar and choose **Settings**; **Profile**
   opens first.
2. Choose **Edit** next to **Name**, **Username**, or **Time zone**, enter your
   update, and choose **Save**.
3. Where your server supports email changes, choose **Edit** next to **Email**,
   enter **New email**, choose **Send link** (or **Send links**), and open the
   confirmation link sent to your inbox.
4. Choose **Sign-in & security** in the **Settings** sidebar.
5. Choose **Change** (or **Set**) next to **Password**, enter **New password**,
   and choose **Change password** (or **Set password**).
6. Under **Where you're signed in**, choose **Sign out** next to another
   browser and confirm **Sign out browser**.
7. To sign out every other browser and end your command-line sign-ins and
   personal tokens at once, choose **Sign out everywhere else…** and confirm
   **Sign out**.

To create, list, or revoke personal tokens for scripts, see the
[command-line token reference](../../reference/scripts/cli.md#lorebay-token).

## What you see now

Profile changes show **Name saved.**, **Username saved.**, **Time zone
saved.**, or **Confirmation link sent.** and update **Profile**. Changing your
password shows **Password changed. Other browsers are signed out.** while
keeping this browser and your agents connected. Signing out removes other
browsers from **Where you're signed in** and shows **Signed out `<browser>`.**
or **Signed out everywhere else.**.

## If it doesn't work

- **No Edit button on Username or Email, or no Change button on Password:** Your
  server uses a users file or does not have email turned on. Ask your server
  admin to make the change.
- **Sign in again to change your password** or **Sign in again to change your
  email:** Enter your current password and choose **Sign in** to confirm the
  change.
- **`<server address>/<username>` is taken.** (or **Use 1 to 63 lowercase
  letters, numbers or hyphens…**): Choose **Try `<suggestion>`**, or pick
  another username using lowercase letters, numbers, and hyphens.
- **Use at least 12 characters.:** Enter a new password between 12 and 128
  characters long.
- **The link to `<address>` expired.:** Choose **Edit** next to **Email** again
  to send a fresh confirmation link.
