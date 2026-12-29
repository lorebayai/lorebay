# Board

The Board screen's text wireframes, one state per heading. [Tasks screens](../overview.md) explains the marks they use.

## Tasks board

Four equal columns inside the centered 1120 px container: **Waiting on you**
(orange count pill, `+` when more pages remain), **Needs a look**, **Working**,
and **Planned**. **Done N** appears as a closed line beneath the columns when
**Done and canceled** is on or unopened results exist.

Each card holds the title (up to 4 lines, hyphens on long words), the 24 px
agent square with its tool badge (tooltip `"{agent}, {tool}"`; people use a
circular face), a dot or failure mark with one short word when something waits
or went wrong (`Question`, `Approval`, `Result`, `Failed`, `Quiet`, `Blocked`,
`Waiting on {name}`, `Returned`), and the wait age once over a day.

**Display** supports **Group** (`State`, `Goal`, `Agent`), **Sort** (`Longest
wait`, `Newest`, `Oldest`), and **Show** (`Goal`, `Done and canceled`).

Stories in Storybook

- Tasks board
- Tasks board on a phone
- Board · Right to left

## Phone, the Tasks board

Three equal tabs (44 px high): **Waiting on you N**, **Needs a look** (with a
red dot while any task failed), and **Working**. Full-width cards sit below the
tabs, and **Planned N** sits as a closed line at the end under every tab.

Stories in Storybook

- Tasks board on a phone
