# Feed

The Feed screen's states, one state per heading. [Catch-up screens](../overview.md) explains the marks they use.

## Feed

Story: Feed.

The Feed renders in a centered 640px column of flat cards, newest activity
first, ending at "You're caught up" and "Earlier". One card groups each task,
goal or space with a 44px tile (agent face with tool mark when
agent-authored), title, single summary line, optional state words, up to two
result links, and a compact Inbox link when a line carries a request. The
whole card opens its task or goal directly. A card counts as seen once the
reader scrolls through all of it, or chooses Mark this card seen in its ⋯
menu. The Display menu in the title row holds Space, Person, Agent, Kind and
Mark all seen (on phones, inside ⋯ in the top bar). New activity waits
behind "3 new · Show". On phones, each card is one flat 56px line with a 32px tile,
truncated title, short word ("2 results", "Done"), unseen dot,
and chevron; failed tasks keep their failure explanation below the row. A space's Activity uses the same cards and seen state with the
space filter fixed.

## More than 50 unseen cards

The Feed lists the newest 50 unseen cards. More changes in your spaces links
to the Activity of each space that has unseen cards past those 50. Then
comes "You're caught up" and Earlier for the cards the reader has seen.
Each space's Activity offers its own pages of unseen cards.

Stories in Storybook

- More than 50 unseen cards
- More than 50 unseen cards · phone

## 50 unseen cards

The unseen cards go straight to "You're caught up" and then Earlier.

Stories in Storybook

- 50 unseen cards
- 50 unseen cards · phone

## Earlier changes

Earlier stays in one place under the cards. While a batch loads, it says so.
A batch that fails leaves the cards as they are, with Try again and what
failed under it. After the last batch, "End of list." takes its place. On a
phone, Earlier opens the seen cards in the same column as the unseen cards.

Stories in Storybook

- Earlier loading
- Earlier failed
- The end of Earlier
