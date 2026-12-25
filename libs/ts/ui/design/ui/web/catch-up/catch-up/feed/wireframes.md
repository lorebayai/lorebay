# Feed

The Feed screen's states, one state per heading. [Catch-up screens](../overview.md) explains the marks they use.

## Feed

Story: Feed.

The Feed's unseen group cards, newest activity first, ending at "You're
caught up". Each change sits in one card: its goal's, else its task's, else
its space's, and one agent's changes fold into one line inside it. A card is
its title, one line naming who did what, and its state. An empty preview
isn't drawn, and a count shows once. A card counts as seen once the reader
scrolls through all of it, or chooses Mark this card seen in its ⋯ menu,
which also holds Mute. New activity waits behind "3 new · Show", beside Mark
all seen. Earlier opens the cards the reader has seen, a batch at a time. A
space's Activity uses the same cards and seen state with the space filter
fixed.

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
