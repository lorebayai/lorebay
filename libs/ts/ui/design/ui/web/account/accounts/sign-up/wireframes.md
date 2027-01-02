# Sign up

The Sign up screen's states and their Storybook stories.
[Accounts screens](../overview.md) explains the marks they use.

## Sign up

The sign-up page at `lorebay.example.com/sign-up`, titled "Create your account"
inside the cardless 412 px outside-the-app frame. An OIDC provider
needs no email confirmation when it reports the address as verified. Any
other address is refused with a line above the email form, such as
"<Provider> didn't share a verified email address, so sign up with your
email instead.", naming the provider. More than two providers fold the rest
into a native "Other ways to sign in" disclosure so every provider remains in
the server HTML without scripts. The lead asks for the address a
setup link names when the page opens from one, and the setup link opens
once the account is made. Below the lead sits its `signUpNotice` place, where a server may add a notice
line above the form. An optional `‹newAccountNotice›` line about creating an
account sits directly above the first provider when providers are shown, or
directly above the account-creating submit button after the fields and checks
when no providers are shown.

Stories in Storybook

- Sign up
- Sign up on a phone
- Sign up from a setup link
- Setup link for a long address
- Setup link that keeps its address private
- Unverified provider address
- Six providers
- Six providers on a phone

Where the account store runs sign-up, the form asks for the email address
alone and prints no password rule: the person gives their name and password
when they confirm the address.

- Sign up by email address alone
- Sign up by email address alone on a phone

Where sign-up is closed, the page says who may sign up and keeps the link
to Sign in.

- Closed sign-up
- Closed sign-up on a phone

Where the server runs sign-up itself, the form ends with a username filled
in from the name. A taken one is refused under the field with a free
suggestion that fills it. The time zone comes from the device, and a field
asks for it only when the server refuses that one.

- Choose a username while signing up
- Username suggested from any script while signing up
- Username taken while signing up
- Username taken while signing up on a phone
- Time zone the server can’t use

## The security check failed

Where the server runs a bot check on sign-up and it fails, Sign up shows
“We couldn’t finish the security check. Your details are kept.” with Try
again below the lead. Try again repeats the check and keeps the typed
values. The submit action reads “Checking…” while the retry runs by
itself. If the check asks for input, the page returns to its opening look
with the check in place. After a successful retry, the status reads
“Security check ready. Your details are kept.”

The check guards every way to sign up: Create account, the email link and
each provider button. These actions wait while the retry runs by itself.
A press made while the check runs by itself waits for it, and goes ahead once
it passes.

- Security check failed
- Checking
- Security check ready

## Sign up, check your email

After an email sign-up, the page names the submitted address, such as
`elena@rowanfield.example`, and reads the same for every address. Change
it opens Sign up with the name and address filled in and stops the link.
After an email link, Send it again runs the security check first. A failed
check shows the same notice. Send it again reads “Checking…” while the
retry runs by itself.

A refused Send it again shows the account store's sentence. Where the account
store runs sign-up, Change it fills in the address alone, and a server with
sign-in providers adds “Nothing after a few minutes? Try Google or GitHub.”,
the same for every address.

Stories in Storybook

- Check your email with other ways in
- Check your email with other ways in on a phone
- Send it again refused
- Send it again refused on a phone
- Check your email
- Check your email on a phone
- Security check failed before sending again
- Checking before sending again

## Confirm an email link

Emailed links for sign-up, recovery and email changes open a Confirm
page. Confirm finishes sign-up, opens Set a new password for recovery,
or confirms an address for an email change. Set a new password asks for it
twice. After either email change confirmation, a plain link opens Profile (or Sign
in when signed out). An expired or used link leaves the address out. For a
sign-up link, Send a new link opens Sign up where the account store runs
sign-up and Sign in where the server runs it; for recovery it opens Forgot
password, and an expired email change link opens Profile (through Sign in when
signed out).

Where the account store can inspect a recovery link without using it, both
the Confirm page and Set a new password name the account ("For <email>.")
above the button or password field, and link that description to the password
field so screen readers announce it on focus. When the browser is signed in to
another account, a second line adds "Confirming switches this browser to this
account." on Confirm and "Saving switches this browser to this account." on Set
a new password. A link that has ended, was used, or was replaced shows "This
link has ended" before anything is typed, with a centered underlined "Back to
sign in" link. If the account store cannot inspect the link without using it,
the page names no account and behaves as before.

Where the account store runs recovery, its link opens Set a new password
itself. Opening it uses nothing: Save password checks both fields, then uses
the link. A password the account store refuses empties both fields, and the
same form takes another. A link that expired or was used says so on saving,
adds “If a newer email from us arrived, use its link.” and says the password
wasn’t saved. When an earlier save’s outcome is unknown, the page reads only
“We don’t know whether your password was saved.” and “This link works once. If
a newer email arrived, use its link.” Until the password is saved, the link
leaves nobody signed in.

Your password is saved reads “Your other devices are signed out. Your
connected tools still work.” An account with no username chooses it after
Continue.

Stories in Storybook

- Confirm the link
- Confirm the link on a phone
- Confirm the recovery link for an account
- Confirm the recovery link for an account on a phone
- Confirm the recovery link switching account
- Confirm the recovery link switching account on a phone
- Set a new password for an account
- Set a new password for an account on a phone
- Set a new password switching account
- Set a new password switching account on a phone
- Confirm an email change
- Confirm the other address
- Expired link

## Confirm a sign-up the account store runs

The lead reads “For maya@acme.com. Enter your name, choose a password and
press Confirm. The link works once.” Below it are Name, Password with the
account store's rule, an optional `‹newAccountNotice›` line, and Confirm.
A refused name or password shows at its field and keeps the typed name.

- Confirm with a name and password
- Confirm with a name and password on a phone
- Name and password refused
- Name and password refused on a phone

An expired or used link adds “If a newer email from us arrived, use its link.”
Its button is Send a new link, which opens Sign up. Where sign-up can't be
offered it is Sign in, with “If you signed up with a setup link, open it
again.” on an invite-only server. Signed in, it is Continue.

- Dead sign-up link
- Dead sign-up link on a phone
- Dead sign-up link on an invite-only server
- Dead sign-up link on an invite-only server on a phone
- Dead sign-up link while signed in
- Dead sign-up link while signed in on a phone

Any other failure reads “Sign-up didn’t finish” over the account store's
sentence, with no form. Where the password may not be saved it goes on to
Forgot password, or to Sign in where recovery isn't offered. Every other
refusal goes to Sign in.

- Sign-up did not finish
- Sign-up did not finish on a phone
- Sign-up did not finish without recovery
- Sign-up did not finish without recovery on a phone
- Sign-up refused at the link
- Sign-up refused at the link on a phone
