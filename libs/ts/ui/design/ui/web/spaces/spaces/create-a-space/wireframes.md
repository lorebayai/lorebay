# Create a space

The Create a space screen's text wireframes, one state per heading. [Spaces screens](../overview.md) explains the marks they use.

## Create a space

In Rowanfield, a 460px dialog (bottom sheet with a handle and no × on
phones) asks for `Name` and `Who can find it` (`Open` or `Private`), with
the address shown behind `Change address`. When the name has no Latin letters
or numbers, the address field opens with a free suggestion and explains why.
When the server refuses an address
and returns a suggestion, a button lets the person try it and moves focus to
the address field. A server's own limit shows its line in the form. Footer
buttons (`Cancel` and `Create space`) share equal full width on desktop and
stack with `Create space` on top on phones or at 200% text size.

Stories in Storybook

- Create
- Create on a phone
- Address taken
- Address taken by someone else
- Address suggested from any script
- Over the limit

## Create a space in a personal namespace

In a Personal namespace the form asks for the name and shows the address.
The new space opens at its address with its setup card, and the space
switcher lists it.

Stories in Storybook

- Create Personal
- Create Personal Phone
- A personal namespace’s first space
- A personal namespace’s first space · phone
