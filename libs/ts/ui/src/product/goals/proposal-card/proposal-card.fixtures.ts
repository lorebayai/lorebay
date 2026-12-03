import { agent, space, world } from "../../story-data/world";
import type { GoalProposal, ProposalRedline } from "./proposal-card";

function fixture<T>(value: T | undefined): T {
  if (value === undefined)
    throw new Error(
      "A proposal needs the underlying goal, changes and author to show its effects.",
    );
  return value;
}

const request = fixture(world.requests.find(({ id }) => id === "r4"));
const launch = fixture(world.goals.find(({ name }) => name === request.goal));
const change = fixture(request.change);
const harbor = fixture(agent(request.agent));

export const launchProposal: GoalProposal = {
  id: request.id,
  revision: "1",
  baseVersion: 2,
  goal: launch.name,
  space: fixture(space(launch.space)).name,
  age: request.age,
  decider: launch.owner,
  forViewer: launch.owner === world.me.person,
  agent: {
    name: harbor.name,
    tone: "tint-1",
    harness: harbor.harness,
    sponsor: harbor.sponsor,
    viewer: world.me.person,
  },
  change: {
    deadline: {
      before: fixture(change.due[0]),
      after: fixture(change.due[1]),
      impact: "easier",
    },
    check: {
      key: "C-4",
      text: change.adds.replace(/^C-4 /u, ""),
      impact: "harder",
    },
  },
  checks: { passed: launch.passed, total: launch.total },
  rationale: fixture(request.why),
};

const pricing = fixture(
  world.goals.find(({ name }) => name === "Crew pricing page"),
);
const quill = fixture(agent(pricing.agent));
const couponCheck = fixture(pricing.checks.find(({ key }) => key === "C-2"));

export const pricingProposal: ProposalRedline = {
  goal: pricing.name,
  checkKey: couponCheck.key,
  baseVersion: 2,
  impact: "easier",
  decider: pricing.owner,
  agent: {
    name: quill.name,
    tone: "tint-1",
    harness: quill.harness,
    sponsor: quill.sponsor,
    viewer: world.me.person,
  },
  rationale: "Two coupons belong to the merged rule, so they stay.",
  words: [
    { id: "existing", text: `${couponCheck.text} ` },
    { id: "added", text: "or merged", kind: "added" },
  ],
  clears: `${quill.name}'s pass on ${couponCheck.key} clears`,
};
