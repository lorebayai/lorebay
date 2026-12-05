import { routePath } from "../routes";
import { world } from "@lorebay/ui/story-data";
import { requiredFixture } from "./required-fixture";
import { cards, type SpaceId, type StreamCard } from "./spaces-shared";

const activity = {
  crew: {
    goal: "G-4",
    author: "Quill",
    update: (count: number) =>
      `I’ve checked the pricing copy in ${String(count)} browser sessions.`,
  },
  research: {
    goal: "G-2",
    author: "Tide",
    update: (count: number) =>
      `I’ve tagged ${String(count)} interview excerpts for the story drafts.`,
  },
  ops: {
    goal: "G-6",
    author: "Scout",
    update: (count: number) =>
      `I’ve matched ${String(count)} receipts in the November batch.`,
  },
} satisfies Record<SpaceId, unknown>;

const spaces: readonly SpaceId[] = [
  "crew",
  "research",
  "crew",
  "ops",
  "crew",
  "crew",
];
const day = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
const time = new Intl.DateTimeFormat("en-US", {
  hour: "numeric",
  minute: "2-digit",
  timeZone: "UTC",
});
const newest = Date.UTC(2026, 10, 18, 16);
const threeHours = 3 * 60 * 60 * 1000;
const olderUnseen = Array.from({ length: 51 }, (_, index): StreamCard => {
  const space = requiredFixture(spaces[index % spaces.length], "Feed space");
  const { goal, author, update } = activity[space];
  const record = requiredFixture(
    world.goals.find(({ key }) => key === goal),
    goal,
  );
  const at = new Date(newest - index * threeHours);
  return {
    id: `${goal}-${at.toISOString()}`,
    space,
    title: record.name,
    key: goal,
    href: routePath("goal", {
      namespace: "rowanfield",
      space: space,
      key: goal,
    }),
    date: day.format(at),
    time: time.format(at).toLowerCase(),
    at: at.toISOString(),
    author,
    headline: update(60 - index),
    changes: [],
  };
});

export const cappedFeedCards = [
  ...cards.filter((card) => !card.pending),
  ...olderUnseen,
];

const firstFiftyUnseen = new Set(
  cappedFeedCards.filter((card) => !card.seen).slice(0, 50),
);
export const fiftyUnseenCards = cappedFeedCards.filter(
  (card) => card.seen || firstFiftyUnseen.has(card),
);
