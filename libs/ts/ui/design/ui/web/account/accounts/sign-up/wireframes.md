# Sign up

The Sign up screen's states and their Storybook stories.
[Accounts screens](../overview.md) explains the marks they use.

## Sign up

The sign-up page at `lorebay.example.com/sign-up`. An OIDC provider
needs no email confirmation when it reports the address as verified. Any
other address is refused with a line above the email form, such as
"<Provider> didn't share a verified email address, so sign up with your
email instead.", naming the provider. The lead asks for the address a
setup link names when the page opens from one, and the setup link opens
once the account is made. Below the lead sits its `signUpNotice` place,
where a server may add a notice line above the form.

Stories in Storybook

- Sign up
- Sign up on a phone
- Sign up from a setup link
- Setup link for a long address
- Setup link that keeps its address private
- Unverified provider address
- Six providers
- Six providers on a phone

Where sign-up is closed, the page says who may sign up and keeps the link
to Sign in.

- Closed sign-up
- Closed sign-up on a phone

Where the server runs sign-up itself, the form ends with a username filled
in from the name. A taken one is refused under the field with a free
suggestion that fills it. The time zone comes from the device, and a field
asks for it only when the server refuses that one.

- Choose a username while signing up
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

Stories in Storybook

- Check your email
- Check your email on a phone
- Security check failed before sending again
- Checking before sending again

## Confirm an email link

Emailed links for sign-up, recovery and email changes open a Confirm
page. Confirm finishes sign-up, opens Set a new password for recovery,
or confirms an address for an email change. After the first email change
confirmation, the page asks the person to open the link sent to their
other address. An expired or used link leaves the address out. Send a
new link opens Sign up or Forgot password.

Stories in Storybook

- Confirm the link
- Confirm the link on a phone
- Confirm an email change
- Confirm the other address
- Expired link
