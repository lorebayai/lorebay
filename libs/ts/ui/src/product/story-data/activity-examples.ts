import { scenarioAgents } from "./scenario-cast";
import { couponUpdate, reconciliationQuestion } from "./work-examples";
import { world } from "./world";

export const catchupUpdates = {
  research: {
    agent: "Tide",
    text: "Customer stories: 6 of 9 interviews coded.",
    age: "20 min",
  },
  crew: couponUpdate,
  ops: { noUpdateSince: "Nov 13" },
} as const;

export const catchupCounts = {
  research: {
    counts: {
      goal: 1,
      result: 2,
      answer: 1,
      knowledge: 1,
      "people-and-live-views": 1,
    },
    goal: { goal: 1, result: 2, knowledge: 1 },
    hiring: { answer: 1 },
    unfiled: { "people-and-live-views": 1 },
  },
  crew: {
    counts: { goal: 2, result: 3, answer: 1, knowledge: 2 },
    goal: { goal: 2, result: 2, answer: 1 },
  },
  ops: { result: 2, answer: 1 },
} as const;

export const catchupScenarioSpaces = [
  {
    id: "emea-month-end",
    name: "EMEA month-end close and vendor reconciliation for the Rotterdam office",
    counts: { goal: 400, result: 620, answer: 180, knowledge: 40 },
    update: {
      agent: scenarioAgents.emea.name,
      text: reconciliationQuestion,
      age: "4 min",
    },
  },
  {
    id: "invoice-approval",
    name: "請求書の確認",
    counts: { goal: 2 },
    update: { agent: "Quill", text: "請求書の確認", age: "1 d" },
  },
  {
    id: "vendor-transfer",
    name: "Überweisung an Müller GmbH",
    counts: { answer: 3 },
    update: { noUpdateSince: "Oct 2" },
  },
  ...["Support", "Sales", "Legal", "Docs", "Design", "Hiring"].map(
    (name, index) => ({
      id: world.spaces.some((space) => space.id === name.toLowerCase())
        ? `demo-${name.toLowerCase()}`
        : name.toLowerCase(),
      name,
      counts: { goal: index % 2, result: 1 },
      update: undefined,
    }),
  ),
] as const;
