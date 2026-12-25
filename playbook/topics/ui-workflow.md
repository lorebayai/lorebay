# UI Workflow

How a UI change is planned, built and polished before review. Imported by the
`AGENTS.md` of every folder that builds UI, beside [brand.md](brand.md) and
the design system's [DESIGN.md](../../libs/ts/ui/design/DESIGN.md).

## What decides

- The frame wins wherever it draws something. A screen's
  [frame](../../libs/ts/ui/design/ui/overview.md) decides what a view shows,
  and `DESIGN.md` decides how it looks.
- References from shipped products settle what the frame leaves open:
  - overflow, wrapping, and long, missing or huge content;
  - empty, loading, error and paused states;
  - phone layouts;
  - hover, press, focus, disclosure and transitions.
- A choice that neither the frame nor a reference settles is a question. Ask
  it; never settle it by taste.
- The frame, `DESIGN.md` and this fragment win over any skill's advice.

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

## Plan

Research the open choices before planning the build. Each UI task in the plan
must carry:

- a **reference lock**: the screens and flows it follows, each with what it
  settles;
- a **decision ledger**: one row per open choice, as decision, reference and
  reason;
- the component or behavior each part is built from, picked in the order
  [Build](#build) gives.

A choice that turns up during the build gets its ledger row before its code.
References stay in the plan: commits, code comments, stories and pull request
text must not name them.

## Build

- Load the `ui-sdk` skill before building or changing a component, and check
  keyboard, focus, ARIA and right-to-left as it says.
- Build each part from the first of these that fits: an `@lorebay/ui`
  component, a ui-sdk component, a behavior from `@ui-sdk/core`, custom code.
  A part built from any but the first joins the UI library.
- Story fixtures must read like a real team's data: names and text at real
  length, plausible counts and a mix of states. They never hold debug text,
  such as `Test 1`, `foo` or lorem ipsum.

## Polish

Once the checks pass, and before every request for review, run a polish pass
over each changed view, on computer and phone, in light and dark:

1. Run `impeccable`'s critique, then its audit, with `DESIGN.md` as the design
   context.
2. Run `emil-design-eng` over the changed interactions: press and hover
   states, transitions, popover origins and tooltip timing.
3. Fix every finding that stays inside the frame, the ledger and `DESIGN.md`.
   A finding that would change what a frame draws is a question.
4. Rerun the fast checks and the changed stories by name; Nightly runs the
   full [story sweep](testing.md#e2e-tests).

Use `impeccable` only to review: never run its `init`, `teach` or `document`
commands, and never write `.impeccable/` config. Where the repo pins these
skills, restore them as [contribution.md](../core/contribution.md#worktrees)
says. Without these skills, review the same points by hand.

## Review

- After the last fix, take screenshots of every changed view, on computer and
  phone, in light and dark. The author must open each one and compare it with
  the frame before asking for review; a passing story sweep doesn't replace
  looking.
- Walk the whole flow on a running server, once as a new person and once as a
  returning one.
- Review each state as the
  [UI library's invariants](../../libs/ts/ui/README.md#invariants) require.
- The pull request must show every visible change before and after, and list
  each polish finding with its fix or the reason it was left.
