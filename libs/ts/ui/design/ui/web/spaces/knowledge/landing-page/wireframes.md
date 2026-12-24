# Knowledge

The Knowledge screen's text wireframes, one state per heading. [Knowledge screens](../overview.md) explains the marks they use.


## Knowledge landing page

The first level of Crew launch's Knowledge. The cover gives its
entry count, new entries and 14 days of reads. The title names what
needs care. The waiting bar opens Review for Elena Ortiz. It counts the
changes still to decide. Someone who may decide a change that waits on
someone else reads `Waiting on Dana Brooks · You can also decide`, with a secondary
button. Anyone else gets no bar. Personal context comes after New entry and
tells nothing about what it holds.

Stories in Storybook

- Knowledge landing page
- Waiting on others
- One change left
- Read-only space
- Worst case

## A change from you or your agents

One quiet line under the page's head counts what Review lists under From you and
your agents: "1 change from you or your agents is waiting for approval.", or
"1 change from you or your agents needs redoing." when one does. It opens
Review, and shows on an empty first page too.

Stories in Storybook

- A change from you or your agents is waiting
- A change from you or your agents needs redoing

## Knowledge landing page, as decks

Each folder opens as a deck and fans its top five cards on
hover, focus or tap. Lay out opens the folder as a grid of cards.
Changed lately gives its three counts. Decks | List switches to rows.

```text
┌ Crew launch › Knowledge ─────────────────────────────────────────────────────────────┐
│ Knowledge               [ Search Knowledge  / ]  [ New entry ]  [ Personal context ] │
│ 312 entries · ◉ 7 changed since you looked · ◌ 4 waiting · ⚑ 3 flagged               │
│ ┌ Waiting on you ──────────────────────────────────────────────────────────────────┐ │
│ │ T-5 Refund policy cleanup · Quill (Codex) for Priya · 3 changes · 2 h [ Review ] │ │
│ └──────────────────────────────────────────────────────────────────────────────────┘ │
│ Folders                                                           Decks | List   A–Z │
│ ┌ Brand voice      9 ┐  ┌ Orders & shipping   41 ┐  ┌ Pricing                24 ┐    │
│ │┌──────────────────┐│  │┌──────────────────────┐│  │┌─────────────────────────┐│    │
│ ││ Tone             ││  ││ Carriers             ││  ││ Discounts           Rule││    │
│ ││ How we sound…    ││  ││ Who ships what…      ││  ││ Who can grant…          ││    │
│ │└──────────────────┘│  │└──────────────────────┘│  │└─────────────────────────┘│    │
│ └─────────── Lay out ┘  └─────────────── Lay out ┘  └────────────────── Lay out ┘    │
│ Glossary · Who to ask                                     top-level entries, as rows │
│ 9 Rules · ▮▮▮▮▮▮▮▯▯ 72% of the Rules limit                             [ All rules ] │
│ Changed lately   This week 11 · This quarter 38 · Settled 263                [ See ] │
└──────────────────────────────────────────────────────────────────────────────────────┘
```


## Knowledge with no entries

The empty first level has the form of other empty pages: the seal,
`No entries yet`, `Agents read what’s written here.` and at most one button.
A reader who may write gets `New entry`, or `Connect your tool` when they
have no connected agent that can write in the space; the header then keeps
New entry. A Viewer and a read-only space get no button. Search and Personal
context stay in the header. A change the reader may decide stays in view in
the waiting bar, and the page's button is then secondary.

Stories in Storybook

- Knowledge with no entries
- Empty space · connect your tool
- Empty, with a proposed change

## Phone, the Knowledge tab

The path bar and rows share one container. Search opens from
the header at any level, and Personal context from More for Knowledge on the
first one. A row opens its entry in place. The dock opens the waiting action
in a sheet. Stat labels wrap inside their tile, the title keeps the page's gap
below the space tabs, and avatars keep the side margin.

Stories in Storybook

- Phone, the Knowledge tab
- Four levels down
- Worst case
