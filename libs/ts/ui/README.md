# @lorebay/ui

Lorebay's reusable React components, styled to the design system and
reviewed in Storybook. Apps compile the library's TypeScript sources and
import its global styles once at their entry point.

## Usage

Run Storybook from the repo root, then open http://localhost:6006:

```bash
moon run libs/ts/ui:storybook
```

Each Storybook's Language toolbar offers a pseudo-locale that lengthens, accents and brackets catalog messages.

Run the library checks and build its static review site:

```bash
moon run libs/ts/ui:tokens libs/ts/ui:format libs/ts/ui:lint libs/ts/ui:stylelint libs/ts/ui:typecheck libs/ts/ui:build-storybook
```

Import a component from its named entry, such as `@lorebay/ui/button`, and
load `@lorebay/ui/styles.css` once. Import the shared sample data from
`@lorebay/ui/story-data`. Its Home widget fixtures also include
`storyAgentSpendInput`, `storyCantOpenInput`, `storyConnectedToolsHome`,
`storyDoneLatelyHome`, `storyKnowledgeToReviewInput`, `storyLatestResults`,
`storyLiveNowInput`, `storyMyGoals`, `storyPinnedInput` and `storyStorageInput`.

StorageBar and the Home Storage widget take parts with an ID, a label and a
size in GB, which can name goals or storage categories. The Storage widget
uses the four storage categories.

## Invariants

- Review every state in both themes and both directions, on all configured
  devices, with touch and keyboard, reduced motion and enlarged text.
- Preserve ui-sdk's composition, prop forwarding and render contract when
  wrapping a part.
- Keep pinned sheets and drawers inside safe areas, with contained scrolling.
- Draw product stories from the shared sample cast in
  `src/product/story-data/`.

## Docs

Start at the [design system](design/DESIGN.md); the brand files are in
[design/brand](design/brand/README.md), and [TRADEMARKS.md](TRADEMARKS.md)
says how the name, logo and seal may be used.
