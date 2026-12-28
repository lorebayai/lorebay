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

const scoutRecord = records.find(({ id }) => id === "scout");
const quillRecord = records.find(({ id }) => id === "quill");
const tideRecord = records.find(({ id }) => id === "tide");

export const storyAgentSpendTwoUnits: AgentSpendRecord[] = [
  ...records,
  ...(scoutRecord && "reportAgeMinutes" in scoutRecord
    ? [
        {
          ...scoutRecord,
          id: "scout:EUR",
          agentId: "scout",
          unit: "EUR",
          asOf: "2026-11-21T11:48:00Z",
          report: {
            kind: "reported" as const,
            amountPeriod: "cumulative" as const,
            amount: 42.5,
            unit: "EUR",
            age: "12 min",
            basis: "mixed" as const,
            goal: world.goals[0]?.name,
          },
          todayAmount: 12,
          dailyAmounts: amounts([5, 6, 4, 8, 7.5]),
        },
      ]
    : []),
  ...(quillRecord
    ? [
        {
          id: "quill:EUR",
          agentId: "quill",
          unit: "EUR",
          asOf: "2026-11-18T10:00:00Z",
          spaceId: quillRecord.spaceId,
          agent: quillRecord.agent,
          agentHref: quillRecord.agentHref,
          report: {
            kind: "stopped" as const,
            lastReported: "Nov 18",
            age: "3 d",
          },
          lastReportedDayId: "2026-11-18",
          dailyAmounts: amounts([2, 3, 1.5]),
        },
      ]
    : []),
];

const euroAmounts = [14, 18.5, 11, -6.5, 22, 19, 15, 12, 20, 17, 16, 13, 18];

export const storyAgentSpendNoDollars: AgentSpendRecord[] = [
  ...(scoutRecord && "reportAgeMinutes" in scoutRecord
    ? [
        {
          ...scoutRecord,
          id: "scout:EUR",
          agentId: "scout",
          unit: "EUR",
          asOf: "2026-11-21T11:48:00Z",
          report: {
            kind: "reported" as const,
            amountPeriod: "cumulative" as const,
            amount: 198,
            unit: "EUR",
            age: "12 min",
            basis: "subscription_share" as const,
            goal: world.goals[0]?.name,
          },
          todayAmount: 14.5,
          dailyAmounts: amounts(euroAmounts),
          knownIntervals: [
            {
              id: "scout-eur-nov-10-12",
              amount: 9.5,
              from: { dayId: "2026-11-10", label: "Tue 2:00 PM" },
              to: { dayId: "2026-11-12", label: "Thu 9:00 AM" },
            },
          ],
        },
      ]
    : []),
  ...(quillRecord && "reportAgeMinutes" in quillRecord
    ? [
        {
          ...quillRecord,
          id: "quill:credits",
          agentId: "quill",
          unit: "credits",
          asOf: "2026-11-21T10:30:00Z",
          report: {
            kind: "reported" as const,
            amountPeriod: "cumulative" as const,
            amount: 120,
            unit: "credits",
            age: "1 h",
            basis: "estimated" as const,
          },
          todayAmount: 8,
          dailyAmounts: amounts([10, 12, 9, 11]),
        },
      ]
    : []),
];

export const storyAgentSpendCorrection: AgentSpendRecord[] = records.map(
  (record): AgentSpendRecord =>
    record.id === "scout" && "reportAgeMinutes" in record
      ? {
          ...record,
          dailyAmounts: amounts([...scout.slice(0, 10), -12.5, 18, 15]),
        }
      : record,
);

export const storyAgentSpendStoppedTwoUnits: AgentSpendRecord[] = tideRecord
  ? [
      {
        id: "tide:usd",
        agentId: "tide",
        unit: "usd",
        asOf: "2026-11-12T09:00:00Z",
        spaceId: tideRecord.spaceId,
        agent: tideRecord.agent,
        agentHref: tideRecord.agentHref,
        report: { kind: "stopped", lastReported: "Nov 12", age: "9 d" },
        lastReportedDayId: "2026-11-12",
        dailyAmounts: amounts([4, 5, 3, 6]),
      },
      {
        id: "tide:EUR",
        agentId: "tide",
        unit: "EUR",
        asOf: "2026-11-17T14:00:00Z",
        spaceId: tideRecord.spaceId,
        agent: tideRecord.agent,
        agentHref: tideRecord.agentHref,
        report: { kind: "stopped", lastReported: "Nov 17", age: "4 d" },
        lastReportedDayId: "2026-11-17",
        dailyAmounts: amounts([2, 3, 4]),
      },
    ]
  : [];
