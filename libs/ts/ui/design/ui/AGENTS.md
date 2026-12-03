Screen orientation:

- @overview.md

## Screen conventions

- Put surfaces every server shows outside its web in `core/` and Shared
  web pages in `web/`. Use a folder per area and a folder per screen. A
  section with one area holds its screens directly.
- Link from `core/` frames only to `core/` frames and
  [DESIGN.md](../DESIGN.md). Link from `web/` frames only to `core/` frames,
  `web/` frames and DESIGN.md. Keep all frame links under `libs/ts/ui/design/`.
- Draw a place a server may fill on a Shared page with a placeholder named
  by its place, such as `‹membersHeader›`.
- Describe shared server behavior and keep Lorebay's commercial terminology
  out of frames. A goal's plan and the sample org's own products, plans and
  prices may appear. Use “users” and “logins” for access and “payment”,
  “payment periods” and “invoicing” for charges.
- Use example hostnames for all Lorebay service addresses and mentions of
  Lorebay domains. Use `lorebay.example.com` for a server on one host. Use
  `lorebay.example.com`, `api.lorebay.example.com` and `mcp.lorebay.example.com`
  for a server on several hosts.
- Draw Core frames in text only. In each `text` frame, give every line of a
  box the same display width. Define shared marks in
  [Reading a frame](core/overview.md#reading-a-frame) and marks used by one
  area in that area's overview.
- Give every folder an `overview.md` linking its contents. Put each screen
  in its own folder with `overview.md` linking each state's heading and
  `wireframes.md` holding the states. Open `wireframes.md` with `# <Screen>`
  and one line, then give each state a `##` heading.
- For a web screen, the stories of its view in `@lorebay/web` are its
  visual frames: one story per state, named after the state's heading. Each
  state's heading and description in `wireframes.md` are its spec. Draw a
  text frame only for a state no story covers.
- Fix every link affected by a rename or move in the same change. Run
  `lychee --offline 'libs/ts/ui/design/ui/**/*.md'` from the repository root
  and require zero broken links.
