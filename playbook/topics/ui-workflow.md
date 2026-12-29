# UI Workflow

How a UI change is planned, built and polished before review. Imported by the
`AGENTS.md` of every folder that builds UI, beside [brand.md](brand.md) and
the design system's [DESIGN.md](../../libs/ts/ui/design/DESIGN.md).

## What decides

- [Every screen](../../libs/ts/ui/design/DESIGN.md#every-screen) wins wherever
  it sets a rule. Where a wireframe under `design/ui/` disagrees with that
  section, the section wins and the wireframe is corrected in the same change.
- A screen's [frame](../../libs/ts/ui/design/ui/overview.md) decides what a
  view shows within those rules, and `DESIGN.md` decides how it looks.
- References from shipped products settle what neither covers: overflow,
  wrapping, empty/loading/error/paused states, phone layouts, hover, press,
  focus, disclosure and transitions.
- A choice that neither the frame, `DESIGN.md` nor a reference settles is a
  question. Ask it; never settle it by taste.
- `DESIGN.md`, the approved wireframe and this fragment win over any skill's
  advice.

## What a view may say

- Every sentence a person reads comes from a message catalog, never a literal
  in the code. The CLI, logs and what only an agent reads are plain English.
- No page, error or message asks a person to run a command or open a terminal
  to finish something. Commands stand only on the CLI's own pages and in a
  coding tool's connect steps.
- A menu, tab, link or button leads only to something that works; what isn't
  built or released isn't shown.
- A placeholder such as "person" never stands as someone's name.
- Remove a step before adding text that explains it.

## What may never be cut

- What a person loses, pays, can't undo, must check, or what failed stays
  visible, on a phone too, in its shortest true form.
- Nothing can be accepted or approved before the text the server requires as
  seen has appeared on the page.
- No button promises what Lorebay does not do.

## Plan

Research the open choices before planning the build. Each UI task carries:

- a **reference lock**: the screens and flows it follows, each with what it
  settles;
- a **decision ledger**: one row per open choice, as decision, reference and
  reason;
- the component or behavior each part is built from, picked in the order
  [Build and skills](#build-and-skills) gives.

A choice that turns up during the build gets its ledger row before its code.
References stay in the plan: commits, code comments, stories and pull request
text must not name them.

## Build and skills

Skills run in this order on every UI change:

1. **Before any component (`ui-sdk`).** Load `ui-sdk`. Build each part from
   the first that fits: an `@lorebay/ui` component, a `ui-sdk` component, a
   behavior from `@ui-sdk/core`, custom code. A part built from any but the
   first joins the UI library. Check keyboard, focus, ARIA and right-to-left
   as `ui-sdk` directs.
2. **When the screens stand (`impeccable`).** Run `impeccable`'s critique,
   then its audit, over every changed screen, on computer and phone, in light
   and dark, with `DESIGN.md` as the design context. Use it only to review:
   never run its `init`, `teach` or `document` commands, and never write
   `.impeccable/` config.
3. **Last (`emil-design-eng`).** Run `emil-design-eng` over the changed
   interactions: press and hover states, focus, transitions, popover origins
   and tooltip timing. Add motion only where the plan calls for it.

Fix every finding that stays inside the frame, the ledger and `DESIGN.md`,
then take the final pictures. A finding that would change a frame is a
question. Rerun the fast checks and changed stories by name; Nightly runs the
full [story sweep](testing.md#e2e-tests). Where the repo pins these skills,
restore them as [contribution.md](../core/contribution.md#worktrees) says.
Without these skills, review the same points by hand.

Story fixtures read like a real team's data: real-length names and text,
plausible counts and a mix of states. Never use `Test 1`, `foo` or lorem ipsum.

## Before review

A change to a screen is not reviewed without all of these:

- **Design followed:** the wireframe, `DESIGN.md` section, decision-ledger row
  or reference lock that decides each changed screen.
- **Word counts:** visible words before and after for each changed part,
  buttons included (a new screen starts at 0).
- **What stayed:** confirm nothing in [What may never be cut](#what-may-never-be-cut)
  was hidden or dropped.
- **Pictures:** final screenshots at 1280 and 390 pixels, light and dark,
  beside today's screen. The author opens each one and checks it against the
  frame before asking for review; a passing story sweep does not replace
  looking.
- **Skills log:** what `ui-sdk`, `impeccable` and `emil-design-eng` found and
  changed, or why a finding was left (skill names stay out of code, commits
  and pull requests). When a skill is unavailable, record that it was
  unavailable and log the equivalent manual check, its findings, and what was
  changed or left.

Walk the whole flow on a running server, once as a new person and once as a
returning one, and review each state as the
[UI library's invariants](../../libs/ts/ui/README.md#invariants) require.
The pull request shows every visible change before and after.
