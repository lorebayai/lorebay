# Spaces

The Spaces screen's text wireframes, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Spaces

Rowanfield’s joined spaces appear in a centered 880px list titled `Spaces`
inside raised rounded cards on desktop with flat 56px one-line rows: tile,
name, lock when private, goal-help words with a dot (no bar), orange waiting
count, and chevron. Joinable spaces appear under `You can join` with `Join`
(or `Join as Space owner…` when allowed) on desktop. On a Private space the
person isn't in, ‹privateSpaceReach› takes the place of `Private` beside the
lock. The Display menu holds `Visibility` (`All`, `Open`, `Private`,
`Archived`) and `Show` (`People and agents`, `About`), remembered per person.
Search starts open in the head above the configured search threshold (or
while searching), and is omitted below it. No match shows the centered empty
state, and zero agent or entry counts are omitted. On phones, rows stay flat
and one line with no button inside, Display sits in ⋯ in the top bar, and
the last row is a 56px list row with a `+` tile, `Join or create a space`,
and chevron (opening a two-choice sheet when both apply, acting directly when
only one applies, and hidden when neither applies). A user's namespace page
lists their personal spaces the same way.

Stories in Storybook

- The org's spaces
- The org's spaces · phone
- No goals
- Empty · can create
- Read-only space
