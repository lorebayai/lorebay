import {
  agent,
  goalChecks,
  person,
  space,
  world,
} from "../../story-data/world";
import { storyLatestResultPreviews } from "../latest-results/latest-results.fixtures";
import type { FeedActor, FeedEvent, FeedPersonRef, FeedProps } from "./feed";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function required<T>(value: T | undefined) {
  if (!value)
    throw new Error("The feed requires a sample record for each update.");
  return value;
}

function personRef(name: string): FeedPersonRef {
  const { id } = required(person(name));
  return { id, name };
}

function author(name: string): FeedActor {
  const { id, tint, harness, sponsor } = required(agent(name));
  return {
    kind: "agent",
    id,
    name,
    harness,
    sponsor: personRef(sponsor),
    tone: tones[tint],
  };
}

function context(
  id: string,
  agentName: string,
  spaceId: string,
  age: string,
  seen = false,
) {
  const { name } = required(space(spaceId));
  return {
    id,
    actor: author(agentName),
    space: { id: spaceId, name },
    age,
    seen,
  };
}

function goal(name: string) {
  const found = required(world.goals.find((goal) => goal.name === name));
  return {
    goalId: `${found.space}/${found.key}`,
    state: found.state,
    checks: goalChecks(found),
  };
}

function task(key: string) {
  return required(world.tasks.find((task) => task.key === key));
}

const tidewater = required(world.requests.find(({ id }) => id === "r1"));
const refundPolicy = required(
  world.knowledge.find(({ title }) => title === "Refund policy"),
);
const pricing = task("T-44");
const refunds = task("T-41");
const kit = task("T-29");
const pricingFile = "pricing-sheet.csv";
const viewer = personRef(world.me.name);

export const storyFeedEvents: readonly FeedEvent[] = [
  {
    ...context("crew-launch-faq-update", "Harbor", "crew", "20 min"),
    ...goal("Crew launch"),
    kind: "goal-update",
    text: "The FAQ and both launch emails match the Crew plan sheet.",
  },
  {
    ...context(tidewater.id, tidewater.agent, tidewater.space, tidewater.age),
    kind: "request",
    text: tidewater.q,
    recipient: viewer,
    amount: tidewater.fig,
  },
  {
    ...context(
      "refund-policy-proposal",
      refundPolicy.by,
      refundPolicy.space,
      refundPolicy.updated,
    ),
    kind: "knowledge",
    text: `Ops & support › ${refundPolicy.title}`,
    state: "to-review",
  },
  {
    ...context(
      `${pricing.key}-result`,
      pricing.agent,
      pricing.space,
      pricing.age,
    ),
    goalId: goal("Crew pricing page").goalId,
    kind: "result",
    taskKey: pricing.key,
    title: pricing.title,
    state: "to-review",
    file: {
      name: pricingFile,
      preview: required(storyLatestResultPreviews[pricingFile]),
    },
  },
  {
    ...context(
      `${refunds.key}-scratchpad`,
      refunds.agent,
      refunds.space,
      "3 h",
    ),
    kind: "scratchpad",
    taskKey: refunds.key,
    title: refunds.title,
  },
  {
    ...context(`${kit.key}-ended`, kit.agent, kit.space, kit.age, true),
    goalId: goal("Crew launch").goalId,
    kind: "task-ended",
    taskKey: kit.key,
    title: kit.title,
    state: "failed",
    note: kit.now,
  },
  {
    ...context("crew-pricing-page-coupon-update", "Quill", "crew", "1 d"),
    ...goal("Crew pricing page"),
    kind: "goal-update",
    text: "Old coupons retired. The pricing page check is next.",
  },
  {
    ...context(
      "holiday-support-rota-achieved",
      "Tide",
      "research",
      "2 d",
      true,
    ),
    goalId: "research/G-4",
    kind: "goal",
    text: "Holiday support rota achieved · 3 of 3 checks",
    checks: { passed: 3, failed: 0, total: 3 },
  },
];

export const storyFeedHome = {
  events: storyFeedEvents,
  viewer,
  seeAll: { href: "/feed" },
} satisfies FeedProps;

export const storyFeedInOps = {
  ...storyFeedHome,
  spaceId: "research",
  seeAll: { href: "/spaces/research/activity" },
} satisfies FeedProps;

export const storyFeedGallery = {
  ...storyFeedHome,
  size: "S",
} satisfies FeedProps;

const longAuthor = "Reconciliation helper for EMEA";

export const storyFeedWorstCase = [
  {
    ...context("emea-close-reconciliation-update", "Scout", "ops", "4 min"),
    actor: {
      kind: "agent",
      id: "reconciliation-helper",
      name: longAuthor,
      tone: "tint-1",
    },
    goalId: "ops/emea-close",
    kind: "goal-update",
    text: "Before we pay anything this month, can you confirm that every vendor invoice in the October and November batches has been matched against its purchase order, that the three disputed Tidewater lines are settled, and that nothing in the EMEA ledger is still marked as pending review?",
  },
  {
    ...context("T-1206-result", "Scout", "ops", "9 d"),
    kind: "result",
    taskKey: "T-1206",
    title: "Überweisung an Müller GmbH",
    figure: "$1,240,000.00",
    state: "to-review",
  },
  {
    ...context(
      "pricing-japanese-invoice-proposal",
      "Quill",
      "crew",
      "1 d",
      true,
    ),
    kind: "knowledge",
    text: "Crew launch › 請求書の確認",
    state: "to-review",
  },
] satisfies readonly FeedEvent[];
