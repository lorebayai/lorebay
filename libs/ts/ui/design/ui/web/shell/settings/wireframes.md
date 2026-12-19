# Settings

The Settings screen's text wireframes, one state per heading. [Navigation screens](../overview.md) explains the marks they use.

## Settings

The person's Settings, a full page within the area rail, keeps its sections in
the shell sidebar on wide screens. On a phone the Me settings index opens from Me
and from Back in a settings page header. The index lists every section the
reader may open in the computer's order, and each opens full screen with Back.
Settings lists only the sections the server shows, with the settings
navigation's place before Developer. Settings
that few people need sit last, under Developer: Tokens, Webhooks,
"API reference ›", which links the reference for what a token reads and
writes, and "Plugin commands ›". On a phone the Me index shows the same order:
the person's sections and the server's entries, then Developer with each link
only where the server shows it, then Help and Sign out. No note tells the
reader to use a computer.

Stories: Profile · Me on a phone.

Phone Me index:

```text
┌───────────────────────────────┐
│ Me                            │
│ (M) Elena Ortiz               │
├───────────────────────────────┤
│ Profile                       │
│ Sign-in & security            │
│ Notifications                 │
│ Appearance                    │
│ ‹settingsNavItems›            │
├───────────────────────────────┤
│ DEVELOPER                     │
│ Tokens                        │
│ Webhooks                      │
│ API reference ›               │
│ Plugin commands ›             │
├───────────────────────────────┤
│ Help                          │
│ Sign out                      │
└───────────────────────────────┘
```
```text
┌──────────┬─────────────────────────────┐
│ Acme ▾   │ Settings › Profile          │
│          ├────────────────────┬────────┤
│ Home     │ Settings           │        │
│ Search   │ Profile          ◀ │        │
│ Inbox 3  │ Sign-in & security │        │
│ Feed     │ Notifications      │   page │
│ Spaces • │ Appearance         │        │
│ Agents   │ ‹settingsNavItems› │        │
│          │ DEVELOPER          │        │
│          │ Tokens             │        │
│          │ Webhooks           │        │
│          │ API reference ›    │        │
│ (M) Maya │ Plugin commands ›  │        │
└──────────┴────────────────────┴────────┘
```

## A personal namespace's settings

Maya's Personal namespace opens "maya settings" from the namespace menu. Its
sections are the ones a server adds in the settings navigation's place, drawn as
the `settingsNavItems` placeholder.
