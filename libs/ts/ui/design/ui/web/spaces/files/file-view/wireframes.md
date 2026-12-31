# File view

The File view screen's text wireframes, one state per heading. [Files screens](../overview.md) explains the marks they use.

## File view

One bar sits above the file: the path back ("Files"), the title, comments and
versions counts, the overflow menu (previous/next file, pin, versions, details,
copy link, and management actions), "Download", and a filled "Review" button
only when the file waits on the reader. From 1000px wide the facts and "What it
backs" sit in a 304px side column with "Versions" closed beneath them; narrower
widths and phones close both "Versions" and "Details" under the preview. A
closed "Versions" row shows "To review" when a version is waiting on review.
Stored images render in flow at full width up to the viewport height, and text
files sit in an 800px centered sheet at 16px on the tray. Arrow Up and Arrow
Down still step between sibling files.

An older version's banner names the newer version and links to it. The link
is a 44px target on a phone.

Stories in Storybook

- File view
- Crew FAQ
- Older file version
- Older file version on a phone
- Read-only space
- Pin a physical file version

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
the main action above the tabs, with See details opening its own page.

## A file Lorebay doesn't scan

The file keeps its name and download action, with the reason Lorebay does not scan it.

Stories in Storybook

- Not Scanned
- Not Scanned Phone

## Compare two versions

Choose two versions to compare their text or images. The version list retains each copy’s provenance.

Stories in Storybook

- Compare two versions
- Compare two versions · phone
- Compare pictures

## Phone, a file

A single phone header shows the back arrow, the serif title, and the overflow
menu (comments first, then pin, navigation, and actions). The bottom dock
holds "Review" when waiting on the reader, else "Download". When "Review" is
the bottom button and a preview exists, "Download" is in the overflow menu.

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
