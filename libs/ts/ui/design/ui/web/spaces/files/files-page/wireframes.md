# Files page

The Files page opens directly as one list. There is no widget page before it,
and `?view=all` redirects to `/files` keeping query parameters.
[Files screens](../overview.md) explains the marks it uses.

## Files list

Desktop shows a 5:3 picture grid (four columns, five from 1500 px) or list
rows via Display. Each tile shows the picture, one-line file name, and
`To review` (orange dot), `Can’t open` (red dot), or age. A reported link
shows who reported it and when below its mark. The server ranks `To review` files first,
then reported links marked `Can’t open` with who and when, then newest, then
stable ID before paging. Reported-link, unscanned, and declined/canceled
warnings always stay visible even when Display facts are off. On desktop list
rows, the `Can’t open` mark sits at the trailing edge and the who/when line sits
below the title and facts.

Display holds `View` (`Grid` / `List`), `Sort` (`Best match` / `Newest` while
searching), `Show` (`Task it came from`, `Agent`, `Size`, `Kind`, all off by
default), and `Reset`.

Up to 20 files without `?q=`, a named search icon (`Search files`) opens and
focuses the search field in place; above 20 files or with `?q=` in the address,
the search field starts open. Filter stays hidden up to 20 files unless active.
Pins stay reachable in a closed `Pinned {count}` row when pins exist or failed.
There is no Upload button on the Files page.

## Search hits

When `file_search` is released, the search words live in `?q=`. The page shows
`Tasks with matches` chips keyed by task ID, then hit groups with file cover,
title, version, match place, snippet, `Can’t open` report details, warnings, and
`Searched the first {amount}` when indexed text was capped. Opening a hit opens
the matched version. Range and Previous/Next controls page through hits.

When `file_search` is off, the search field stays hidden unless `?q=` is
present in the address. An explicit `?q=` shows the failed state while keeping
the query visible.

## Nothing found

Search-query misses keep the heading and search bar, hide `Display`, show the
searching seal, and offer a white secondary `Clear search` button. Filter-only
misses keep `Display`, the empty seal, and `Clear filters`.

## Failed

Failed loads and failed searches keep the query visible, omit `Display`, and
offer `Load again`.

## Empty, See the tasks

Empty spaces omit the page title and center a 112 px seal, `No files yet`,
`Files come from tasks and stand here.`, and `See the tasks`. Writers also have
a quiet `Copy prompt` button.

## Empty, Connect your AI

When a writer has no connected agent and `my_agents` is released, the empty
space shows `Connect your AI` as its primary action and a quiet `Copy prompt`
button.

## Phone, Files list

Phone rows are flat 56 px lines: 36 px thumbnail, one-line title with ellipsis,
and compact status marks (`To review` or `Can’t open` with a dot, and labeled
icons when warnings share the row) or the
first toggled Display fact when there is no status. Warnings never hide behind
`To review` or each other, and the title stays readable at 320 px and 200% text
size. Phone search hit rows are single tappable rows with a decorative chevron
that expand to show version, match place, snippet, `Can’t open` report details,
searched prefix cap, and `Open file`. Display opens as a bottom sheet from an
explicit `Display` button offering one optional fact at a time.
