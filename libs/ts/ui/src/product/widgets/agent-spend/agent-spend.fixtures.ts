import {
  amounts,
  days,
  quill,
  quillInterval,
  reports,
  scout,
  scoutInterval,
  worstSpendSamples,
} from "../../story-data/spend-examples";
import { world } from "../../story-data/world";
import type { AgentSpendProps, AgentSpendRecord } from "./agent-spend";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

const records: AgentSpendRecord[] = world.agents.flatMap(
  ({ id, name, vendor, harness, tint, space }) => {
    const data = Object.entries(reports).find(
      ([agentId]) => agentId === id,
    )?.[1];
    return data
      ? [
          {
            ...data,
            id,
            spaceId: space,
            agent: { name, vendor, harness, tone: tones[tint] },
            agentHref: `/agents/${id}`,
          },
        ]
      : [];
  },
);

const budgetPaces = [
  { name: "Crew launch", pace: 197 },
  { name: "Vendor payments", pace: 240 },
  { name: "Crew pricing page", pace: 127 },
  { name: "Q4 customer stories", pace: 135 },
];

export const storyAgentSpendInput = {
  records,
  days,
  budgets: world.goals.flatMap(({ key, name, space, budget }) => {
    const pace = budgetPaces.find((goal) => goal.name === name)?.pace;
    return budget && pace !== undefined
      ? [
          {
            id: `${space}-${key}`,
            name,
            spaceId: space,
            used: budget.used,
            limit: budget.cap,
            pace,
          },
        ]
      : [];
  }),
} satisfies Pick<AgentSpendProps, "records" | "days" | "budgets">;

const scoutAllocated = [scout[0] ?? 0, 0, 0, 0, ...scout.slice(4)];
const quillAllocated = quill.slice(0, 8);

export const storyAgentSpendKnownIntervals = records.map(
  (record): AgentSpendRecord => {
    if (
      !("reportAgeMinutes" in record) ||
      (record.id !== "scout" && record.id !== "quill")
    )
      return record;
    const isScout = record.id === "scout";
    const allocated = isScout ? scoutAllocated : quillAllocated;
    const interval = isScout ? scoutInterval : quillInterval;
    const todayAmount = isScout ? record.report.amount : 0;
    return {
      ...record,
      report: {
        ...record.report,
        amountPeriod: "cumulative",
        amount: allocated.reduce(
          (sum, daily) => sum + daily,
          todayAmount + interval.amount,
        ),
      },
      todayAmount,
      dailyAmounts: amounts(allocated),
      knownIntervals: [interval],
    };
  },
);

export const storyAgentSpendKnownIntervalOnly =
  storyAgentSpendKnownIntervals.flatMap((record): AgentSpendRecord[] =>
    record.id === "quill" && "reportAgeMinutes" in record
      ? [
          {
            ...record,
            report: {
              ...record.report,
              amount: quillInterval.amount,
              amountPeriod: "cumulative",
            },
            todayAmount: 0,
            dailyAmounts: undefined,
          },
        ]
      : [],
  );

export const storyAgentSpendPartialInterval =
  storyAgentSpendKnownIntervalOnly.map((record): AgentSpendRecord => ({
    ...record,
    knownIntervals: [
      {
        id: "quill-nov-6-9",
        amount: quillInterval.amount,
        from: { dayId: "2026-11-06", label: "Fri 4:00 PM" },
        to: { dayId: "2026-11-09", label: "Mon 9:00 AM" },
      },
    ],
  }));

export const storyAgentSpendWorstCase = worstSpendSamples;
