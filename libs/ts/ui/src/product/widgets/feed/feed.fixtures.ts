import { invoiceKnowledgeProposal } from "../../story-data/knowledge-examples";
import {
  reconciliationQuestion,
  couponUpdate,
} from "../../story-data/work-examples";
import { scenarioAgents } from "../../story-data/scenario-cast";
import {
  deliveredResults,
  resultScenarios,
} from "../../story-data/result-examples";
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
const pricingResult = required(
  deliveredResults.find(({ taskKey }) => taskKey === pricing.key),
);
const pricingFile = required(
  world.files.find(({ name }) => name === pricingResult.file),
);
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
      `${pricingResult.taskKey}-result`,
      pricingResult.agent,
      pricingFile.space,
      pricingResult.age,
    ),
    goalId: goal(pricingResult.goal).goalId,
    kind: "result",
    taskKey: pricingResult.taskKey,
    title: pricingResult.title,
    state: pricingResult.review,
    file: {
      name: pricingFile.name,
      preview: required(storyLatestResultPreviews[pricingFile.name]),
    },
  },
  {
    ...context(`${refunds.key}-live-view`, refunds.agent, refunds.space, "3 h"),
    kind: "live-view",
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
    ...context(
      couponUpdate.id,
      couponUpdate.agent,
      couponUpdate.space,
      couponUpdate.age,
    ),
    ...goal("Crew pricing page"),
    kind: "goal-update",
    text: couponUpdate.text,
  },
  {
    ...context(
      "customer-interview-round-achieved",
      "Tide",
      "research",
      "2 d",
      true,
    ),
    ...goal("Customer interview round"),
    kind: "goal",
    text: "Customer interview round achieved · 3 of 3 checks",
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

export const storyFeedWorstCase = [
  {
    ...context(
      "emea-close-reconciliation-update",
      "Scout",
      resultScenarios.emeaClose.spaceId,
      "4 min",
    ),
    actor: {
      kind: "agent",
      ...scenarioAgents.emea,
      tone: "tint-1",
    },
    goalId: `${resultScenarios.emeaClose.spaceId}/${resultScenarios.emeaClose.goal.id}`,
    kind: "goal-update",
    text: reconciliationQuestion,
  },
  {
    ...context(
      `${resultScenarios.mullerTransfer.taskKey}-result`,
      resultScenarios.mullerTransfer.agent,
      resultScenarios.mullerTransfer.spaceId,
      "9 d",
    ),
    kind: "result",
    taskKey: resultScenarios.mullerTransfer.taskKey,
    title: resultScenarios.mullerTransfer.title,
    figure: "$1,240,000.00",
    state: "to-review",
  },
  {
    ...context(
      invoiceKnowledgeProposal.id,
      invoiceKnowledgeProposal.proposer,
      invoiceKnowledgeProposal.spaceId,
      invoiceKnowledgeProposal.age,
      true,
    ),
    kind: "knowledge",
    text: `${space(invoiceKnowledgeProposal.spaceId)?.name ?? invoiceKnowledgeProposal.spaceId} › ${invoiceKnowledgeProposal.title}`,
    state: "to-review",
  },
] satisfies readonly FeedEvent[];
