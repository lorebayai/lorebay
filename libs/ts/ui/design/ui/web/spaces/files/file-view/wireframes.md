# File view

The File view screen's text wireframes, one state per heading. [Files screens](../overview.md) explains the marks they use.

## File view

One bar sits above the full-width tray. It has the path back ("Files"), the
28px title, comments and version counts, the menu, "Download", and a filled
"Review" when the file waits on the reader. Versions and Details open on
request in a 400px overlay on desktop and a full screen on phone. Versions
show a date, face or agent mark, and "Now" on the latest live copy. On a
phone, choose an older version to reach "Use this version again" in its menu.
Details carry
the selected version's number, provenance, verdict, scan and work state,
and the original description when corrected. Embedded files use disclosures
within their existing panel.

Stored images render as large as fit. Text files sit in an 800px centered
sheet at 16px. Arrow Up and Arrow Down step between sibling files.

An older version's banner names the newer version and links to it. The link
is a 44px target on a phone.

Stories in Storybook

- File view
- Crew FAQ
- Older file version
- Older file version on a phone
- Read-only space
- Pin a physical file version
- One version
- Long file name
- Versions panel
- Details panel

## Hidden text in a file

Source shows the run of hidden text and places the reader at its location.

Stories in Storybook

- Hidden text in a file
- Hidden text in a file · phone

## Work declined or canceled

A file of work that was declined or canceled says "work declined" or "work
canceled" beside its version, in the version list and on a link's card. Its
task link leads to who decided and why.

Stories in Storybook

- Work declined
- Work declined on a phone

## No preview

The Files back control and More menu sit in the top bar. The sunken tray
centers the same 560px raised sheet as the [link card](../link-card/wireframes.md).
The sheet shows the file kind, its size when known, the filename and a sunken
no-preview message. Storage and secret-check facts appear in rows when
recorded. See details holds the file's versions and context. Download fills
the sheet's width. On a phone, the bar holds the filename and the dock keeps
"Share or save" above the tabs when the browser supports sharing the file,
with "Download" available otherwise. When review waits, "Review" uses the
dock and the file transfer action moves to More. See details opens its own
page.

## A file Lorebay doesn't scan

The file keeps its name and download action, with the reason Lorebay does not scan it.

Stories in Storybook

- Not Scanned
- Not Scanned Phone

## Compare two versions

The 280px Versions column stands beside the comparison on desktop.
"Compare with" reveals the pair selectors. When the comparison ends at an
older copy, its row is marked "To version". The selectors are already visible
on narrow screens. Markdown shows whole paragraphs with struck-through
removals and bold, underlined additions. Source is available when the
versions can be rendered as Markdown. Matching pictures use a before/after
slider and pictures of different sizes are side by side. Readers can use an
older copy again with "Use this version again".

Stories in Storybook

- Compare two versions
- Compare two versions · phone
- Compare pictures

## Phone, a file

A single phone header shows the back arrow, the serif title, and the overflow
menu with Comments first. The bottom dock holds "Review" when waiting on the
reader, otherwise "Share or save" if supported for the file or "Download".
When "Review" fills the dock, the file action is in the menu.

Stories in Storybook

- Phone, a file · phone
- Crew FAQ · phone
- Pin a physical file version on a phone

## A file people attached

An attached file shows its author and where it is used, with Remove available to those who may act.

Stories in Storybook

- A file people attached
- Attached Phone
- Remove Attachment

- A file in an open proposal
- A file in an open proposal on a phone

## Rendered Markdown

The preview sheet uses serif headings above the file's body and tables.
Source and the control for revealing hidden runs sit together at the end of
the first row, beside the leading heading where it fits. Source shows numbered
lines and keeps the run count in the header. The preview limit appears below
both views.
An image in Markdown shows its alt text and address. Opening the address
is a separate choice.

Stories in Storybook

- Rendered Markdown
- Rendered Markdown on a phone

## Pages and slides

One page or slide fills the tray with a compact pager below it. Press the
page count to open the scrollable strip of thumbnails and choose a page.
On a phone, swipe across the page to move to the next or previous one.

Stories in Storybook

- Page images
- Page images phone

## Preview load failure

The raised sheet names the kind and size and explains why the preview could
not load. For an unknown kind, show its extension. The explanation for a
known reason uses the reader's language. Download is available from the sheet
or the phone dock.

Stories in Storybook

- Preview load failure
- Preview load failure on a phone
