# Not found

The shared unavailable-address page and the states a link can open.

## In the app

The shell keeps its place. The page title, tabs and breadcrumb are absent.
The binoculars seal (112 px), “We can't open this page”, “The link may be old,
or you may not have access. Ask the person who sent it.” and one primary button
(“Go to Home” only when Home is available, otherwise a neutral back label) sit
centered in the shell content. On a phone the button spans the content width.

Stories in Storybook

- In the app
- In the app on a phone

## No access (reads the same)

An address the person cannot open shows the same page as an unknown
address.

Stories in Storybook

- No access
- No access on a phone

## Outside the app

The binoculars seal (184 px), the same title and one primary way back sit
vertically centered in the cardless 412 px frame outside the shell.

Stories in Storybook

- Outside the app
- Outside the app on a phone

## Signed out (opens Sign in)

Sign in resumes the address the person opened.

Stories in Storybook

- Signed out
- Signed out on a phone

## Moved

The link opens the current location and a banner says what moved.

Stories in Storybook

- Moved
- Moved on a phone

## Removed from a space

After the person loses access to the space, its links open the same
unavailable-address page. The space drops out of navigation and search.

Stories in Storybook

- Removed from a space
- Removed from a space on a phone

## Removed

For an authorized space reader only, a removed Knowledge entry shows its title
once on the cover (no repeated heading in the reading panel), a 112 px seal,
“<Actor> removed this on <date>.”, a primary “Open Knowledge” button, and a
quiet “See details” action reaching History while keeping a direct Copy link
control available on both desktop and phone covers. Outsiders get the generic
unavailable page.

Stories in Storybook

- Removed
- Removed on a phone

## Agent-only link notice

For an authorized record whose web page is not shown, the in-shell notice uses
the rail-only workspace on desktop and the namespace header with Search on
phones (no space sidebar or space tabs). It centers the 112 px seal, title,
optional request status, tool-free instruction (“This <kind> opens in your
agent. Copy the prompt and paste it in its chat.”; phone: “Copy the prompt and
paste it in its chat.”), stacked 200 px primary “Copy prompt” and quiet
“Open <Space>”, and a closed “Details” disclosure holding the prompt, metadata,
and key (auto-opening and selecting the prompt on clipboard failure).

## Version not kept

The link opens the current version. A banner names the deleted version
and the one the person is reading.

Stories in Storybook

- Version not kept
- Version not kept on a phone

## Server error

When the page fails to load, the shell centers the snapped-rope seal, a
title, one line and a primary Try again button. When the page's own list
fails, the page title and tabs stay. The centered state beneath them uses
the 112px seal and a `headline-md` title.

Stories in Storybook

- Server error
- Server error on a phone

## Offline

When nothing has loaded, the shell centers the worried seal, a title, one
line and one primary Try again button. When data has loaded, it stays in
place. A warning notice under the title offers Try again at the end of the
line on desktop and below it on a phone. Where a proxy answers for a server
it can't reach, the notice says that Lorebay is away for a moment, not that
the person is offline.

Stories in Storybook

- Offline
- Offline on a phone

## Loading

The shell keeps its place and shows the page's loading skeleton.

Stories in Storybook

- Loading
- Loading on a phone

## Decision link as another account

When a person returns to a decision link signed in as an account that cannot
open the request, the server responds with the generic unavailable-address page
without blocking on a profile lookup. Only after the browser matches a held
return whose stored viewer differs from the current session does the page fetch
the signed-in viewer's email (when profiles are released) and show the
wrong-account state with Change account (which signs out and returns to the
decision link with its `resume` parameter stripped) and Go to Home. If the
email is unavailable or the return does not match, it falls back to the generic
outside-the-app page (keeping the sent/other-account lead sentence only for a
matching held return). Nothing about the request is revealed.

Stories in Storybook

- Decision link as another account
- Decision link as another account on a phone
- Decision link as another account after send
- Decision link as another account after send on a phone
