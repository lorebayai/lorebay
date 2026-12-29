# Unsubscribe

An email's footer link opens this page outside the app shell, in the shared
cardless 412 px frame (`surface` edge to edge, centered logo). Outcome states
(off, kept, invalid) center the 184 px seal, title, sentence and action.

## Asks first

“Turn off request emails?” asks before changing the preference. “When
off, requests still show in your Inbox.” Turn them off applies the
change. Keep them on leaves the preference unchanged.

Stories in Storybook

- Asks first
- Asks first on a phone

## Request emails are off

The page confirms that request emails are off and requests still show in
the Inbox. All your email settings opens Notifications.

Stories in Storybook

- Request emails are off
- Request emails are off on a phone

## Request email settings are unchanged

After Keep them on, the page says “Your email settings are unchanged.”
The person can turn request emails off or open All your email settings.

Stories in Storybook

- Request email settings are unchanged
- Request email settings are unchanged on a phone

## Invalid link

“This unsubscribe link doesn't work.” Open your email settings takes the
person to Notifications.

Stories in Storybook

- Invalid link
- Invalid link on a phone

## Slow

The action reads “Turning them off…” while the change is being saved.

Stories in Storybook

- Slow
- Slow on a phone

## Offline

The page keeps the question and shows an offline notice. The action
stays available for retry.

Stories in Storybook

- Offline
- Offline on a phone

## Loading

The page shows its loading card while it checks the link.

Stories in Storybook

- Loading
- Loading on a phone

## Summary email

“Turn off the summary email?” asks about the summary email alone. Updates still show in
Lorebay.

Stories in Storybook

- Turn off the summary email
- Turn off the summary email on a phone

## Summary email is off

The page confirms that the summary email is off and points to email settings.

Stories in Storybook

- Summary email is off
- Summary email is off on a phone

## Summary email settings are unchanged

After Keep it on, the page says “Your email settings are unchanged.”
The person can turn the summary email off or open All your email settings.

Stories in Storybook

- Summary email settings are unchanged
- Summary email settings are unchanged on a phone
