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
"API reference ›", and "Plugin commands ›". On a phone the Me index shows the same order:
the person's sections and the server's entries, then Developer with each link
only where the server shows it, then Help (with "API reference ›" where the
server shows it) and Sign out. No note tells the
reader to use a computer.

Stories: Profile · Me on a phone.

Phone Me index (inline page above the bottom tabs, with Me selected):

```text
┌───────────────────────────────┐
│ (M) Elena Ortiz          [⋯]  │
├───────────────────────────────┤
│ My agents  • 1 waiting on you›│
├───────────────────────────────┤
│ Profile                    ›  │
│ Sign-in & security         ›  │
│ Notifications              ›  │
│ All settings               ▾  │
├───────────────────────────────┤
│ Rowanfield                    │
│ Members                    ›  │
├───────────────────────────────┤
│ Home  Inbox  Feed  Spaces [Me]│
└───────────────────────────────┘
```
(`⋯` opens Appearance, available Tokens, Help, and Sign out. Desktop omits the breadcrumb above the centered 640 px column, widening to 880 px from 1000 px of page width; 1280 px viewports keep 640 px. Phone settings pages show one `← <Title>` header line without the org/search bar.)
```text
┌──────────┬─────────────────────────────┐
│ Acme ▾   │ Settings           │        │
│ Home     │ Profile          ◀ │        │
│ Search   │ Sign-in & security │        │
│ Inbox 3  │ Notifications      │  640px │
│ Feed     │ Appearance         │  page  │
│ Spaces • │ ‹settingsNavItems› │        │
│ Agents   │ DEVELOPER          │        │
│          │ Tokens             │        │
│          │ Webhooks           │        │
│          │ API reference ›    │        │
│ (M) Maya │ Plugin commands ›  │        │
└──────────┴────────────────────┴────────┘
```

## A personal namespace's settings

Maya's own org opens "Maya Chen's org settings" from the namespace menu. Its
sections are the ones a server adds in the settings navigation's place, drawn as
the `settingsNavItems` placeholder.
