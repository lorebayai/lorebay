# Product screens

`design/ui/` holds the agreed screens in two groups. Where a page's view in
`@lorebay/web` has stories, they fix what each state holds. The wireframe fixes what a state
without a story holds. [DESIGN.md](../DESIGN.md) sets how it looks.

Each area has a folder, with a folder per screen. Sections that cover one
area, such as `web/shell/`, hold their screens directly. Each folder's
`overview.md` links to its contents. A screen's `overview.md` links to its
states in `wireframes.md`, which describes each state and draws those
without a story.

## Groups

| Group | Screens of |
| --- | --- |
| [Core](core/overview.md) | The surfaces every server shows the same way, outside its web: what an agent says in chat, cards and forms in chat apps and coding tools, what agents read, and the emails Lorebay sends. |
| [Web](web/overview.md) | The Shared pages every server's web shows. |
