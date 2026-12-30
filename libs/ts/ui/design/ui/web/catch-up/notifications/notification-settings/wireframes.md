# Notification settings

The Notification settings screen's states and their Storybook stories. [Notifications screens](../overview.md) explains the marks they use.

## Settings, Notifications

In a centered 640 px card with a scope line above it ("Applies to every
organization and personal space."), Request emails explains its Inbox and
summary-email consequence and ends with a switch. Summary email has its own
switch, with How often, Time (picked from a list of whole hours) and Skip
quiet days under it while the summary email is on. On a phone, the schedule
collapses into one tappable summary row that opens a sheet with frequency,
time and time zone. A second card holds Muted items (where `mutes` is
released), Always sent and Preview email (full width on a phone), opening the
email example in a dialog with a labeled close control on a computer and in a
sheet on a phone. On a phone each option row and switch has a 44px touch
target.

The summary email example shows the summary email title and its first request row.

Storybook: Notifications · phone · Request email only · phone.

Stories: Request email preview · phone · Weekly summary email · phone · Muted items · phone · Always sent · phone.
