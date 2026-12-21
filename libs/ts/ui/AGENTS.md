Follow these playbook fragments:

- @../../../playbook/topics/brand.md
- @../../../playbook/topics/ui-workflow.md
- @design/DESIGN.md

## UI library conventions

- Read a ui-sdk part's installed component page before wrapping it. Give each
  part a same-named Lorebay part, merge its CSS Module class with `className`
  through `cx`, and forward every other prop. Type props as
  `Omit<ComponentProps<typeof UiPart>, "className"> & { className?: string }`
  plus the component's variants. Keep ui-sdk's composition and add parts only
  when the component specification calls for them.
- Render own primitives with `renderElement(tag, mergeProps(own, props), render)`
  and type their props as `PartProps<"<tag>">` from `@ui-sdk/react/primitive`.
- Type variants as string unions and render them as `data-variant` and
  `data-size`. Style states from ui-sdk's rendered attributes; inspect its
  slots before writing selectors.
- Menu, Popover and Dialog forward `presentation`, defaulting to `"auto"`.
  Style both layouts from `data-presentation` and follow DESIGN.md's Sheets
  entry. Use `src/primitives/sheet-motion/` for the reduced-motion fades of
  these sheets and pointer-driven Drawer. ui-sdk drives regular motion and
  swipes.
  Their `OpenOnPhone` stories pass `presentation="sheet"`, since `"auto"`
  chooses sheets only on touch devices.
- Under `@media (pointer: coarse)`, make controls, menu items, list rows and
  sidebar items at least `--space-target-touch` tall. Extend a smaller
  standalone control's hit area with a centered, absolutely positioned
  `::before` square of that size; keep its layout unchanged. Text fields use
  `--type-body-lg`.
- Parts pinned to a screen edge pad the touched edges by
  `env(safe-area-inset-*)`; full-height parts use `dvh`. Popups, sheets,
  drawers and scroll areas set `overscroll-behavior: contain`.
- Render indicators, including chevrons, checks, the password eye, steppers
  and close buttons, with Lucide through `Icon`, replacing ui-sdk's icons.
- Stories cover every variant and size, disabled, long content at phone
  width and each component's states. Phone stories, popup `OpenOnPhone`
  stories included, set `globals.viewport` to the phone option.
- A story that should hold in both directions carries the `rtl` tag; a story
  that exists only to show right-to-left pins `globals.direction` and carries
  no `rtl` tag.
- Add a missing visual value to DESIGN.md's `components` block with the
  component that needs it. Name entries `<component>` and
  `<component>-<variant-or-state>`; use the format's supported properties and
  token references wherever a token exists. CSS reads `--<entry>-<property>`.
- Add a component only with a screen that uses it.
- Stories under `src/product/` take their people, agents, spaces and records from
  `src/product/story-data/`, never from data of their own. A primitive's or
  pattern's story that shows product parts lives in
  `src/product/compositions/`.
- A story draws a place a server may fill with `SlotPlaceholder`, named by
  its place, such as `‹membersHeader›`, and imports nothing a server fills it
  with.
- Stories, fixtures and `design/` examples show only shared server behavior.
  Use `lorebay.example.com` in every Lorebay address and domain mention.
  Keep the sample org's domain, fixture domains and third-party tool hosts.
- Use public vocabulary throughout story, fixture and design examples,
  including identifiers, literals and prose. Keep Lorebay commercial
  terminology out. The sample org may describe its own products, plans and
  prices using the same vocabulary. Use “users” and “logins” for access and
  “payment”, “payment periods”, “invoicing” and “pricing” for its charges.
- Brand files in `design/brand/` change only by adding exported files;
  parts read them in place.

- @README.md
