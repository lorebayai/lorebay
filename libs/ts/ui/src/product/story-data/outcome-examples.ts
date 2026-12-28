import { scenarioGoals } from "./work-examples";

type Counts = Partial<
  Record<
    "checksFailed" | "resultsReturned" | "resultsDeclined" | "tasksFailed",
    number
  >
>;
type Outcome = { current?: Counts; previous?: Counts; reasons?: string[] };

export const goalOutcomes: Readonly<Record<string, Outcome>> = {
  "G-1": {
    current: { checksFailed: 1, tasksFailed: 1 },
    reasons: [
      "Draft 1 promised 50 users",
      "Can't open the launch email preview",
    ],
  },
  "G-6": { previous: { tasksFailed: 1 } },
  "G-4": {
    current: { resultsReturned: 1 },
    previous: { resultsReturned: 2 },
    reasons: ["Missing the student discount"],
  },
  "G-2": { previous: { resultsReturned: 1 } },
  "G-3": {},
  "G-5": {
    current: { resultsReturned: 1 },
    reasons: ["FAQ quotes the old prices"],
  },
};

export const unfiledOutcome = {
  id: "research-unfiled-outcome",
  spaceId: "research",
  previous: { resultsDeclined: 1 },
} as const;

export const worstGoalOutcomes: Readonly<Record<string, Outcome>> = {
  [scenarioGoals.reconciliation.id]: {
    current: { tasksFailed: 39, resultsDeclined: 2 },
    reasons: ["Can't open the bank export", "No update for 7 days"],
  },
  [scenarioGoals.muller.id]: { previous: { tasksFailed: 140 } },
  [scenarioGoals.invoice.id]: {
    current: { resultsDeclined: 1 },
    previous: { checksFailed: 1 },
    reasons: ["Wrong currency"],
  },
};

type AgentCounts = Partial<
  Record<
    "resultsReturned" | "resultsDeclined" | "tasksFailed" | "tasksCanceled",
    number
  >
>;
export type AgentOutcome = {
  id: string;
  current: AgentCounts;
  previous?: AgentCounts;
};

export const agentOutcomes: readonly AgentOutcome[] = [
  { id: "juno", current: {} },
  {
    id: "pixel",
    current: { resultsReturned: 2, resultsDeclined: 1, tasksFailed: 1 },
    previous: { resultsReturned: 1 },
  },
  {
    id: "quill",
    current: { resultsReturned: 2, tasksCanceled: 1 },
    previous: { resultsReturned: 3, tasksFailed: 1 },
  },
];

export const emptyAgentOutcomes: readonly AgentOutcome[] = [
  { id: "juno", current: {} },
  { id: "pixel", current: {}, previous: {} },
];
