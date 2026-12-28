import {
  amounts,
  days,
  multiUnitExamples,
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
          id: multiUnitExamples.scoutEur.id,
          agentId: "scout",
          unit: multiUnitExamples.scoutEur.unit,
          asOf: multiUnitExamples.scoutEur.asOf,
          report: {
            kind: "reported" as const,
            amountPeriod: "cumulative" as const,
            amount: multiUnitExamples.scoutEur.amount,
            unit: multiUnitExamples.scoutEur.unit,
            age: multiUnitExamples.scoutEur.age,
            basis: "mixed" as const,
            goal: world.goals[0]?.name,
          },
          todayAmount: multiUnitExamples.scoutEur.todayAmount,
          dailyAmounts: amounts(multiUnitExamples.scoutEurDaily),
        },
      ]
    : []),
  ...(quillRecord
    ? [
        {
          id: multiUnitExamples.quillQuietEur.id,
          agentId: "quill",
          unit: multiUnitExamples.quillQuietEur.unit,
          asOf: multiUnitExamples.quillQuietEur.asOf,
          spaceId: quillRecord.spaceId,
          agent: quillRecord.agent,
          agentHref: quillRecord.agentHref,
          report: {
            kind: "stopped" as const,
            lastReported: multiUnitExamples.quillQuietEur.lastReported,
            age: multiUnitExamples.quillQuietEur.age,
          },
          lastReportedDayId: multiUnitExamples.quillQuietEur.lastReportedDayId,
          dailyAmounts: amounts(multiUnitExamples.quillQuietEurDaily),
        },
      ]
    : []),
];

export const storyAgentSpendNoDollars: AgentSpendRecord[] = [
  ...(scoutRecord && "reportAgeMinutes" in scoutRecord
    ? [
        {
          ...scoutRecord,
          id: multiUnitExamples.noDollarsEur.id,
          agentId: "scout",
          unit: multiUnitExamples.noDollarsEur.unit,
          asOf: multiUnitExamples.noDollarsEur.asOf,
          report: {
            kind: "reported" as const,
            amountPeriod: "cumulative" as const,
            amount: multiUnitExamples.noDollarsEur.amount,
            unit: multiUnitExamples.noDollarsEur.unit,
            age: multiUnitExamples.noDollarsEur.age,
            basis: "subscription_share" as const,
            goal: world.goals[0]?.name,
          },
          todayAmount: multiUnitExamples.noDollarsEur.todayAmount,
          dailyAmounts: amounts(multiUnitExamples.noDollarsEurDaily),
          knownIntervals: [multiUnitExamples.noDollarsEur.interval],
        },
      ]
    : []),
  ...(quillRecord && "reportAgeMinutes" in quillRecord
    ? [
        {
          ...quillRecord,
          id: multiUnitExamples.noDollarsCredits.id,
          agentId: "quill",
          unit: multiUnitExamples.noDollarsCredits.unit,
          asOf: multiUnitExamples.noDollarsCredits.asOf,
          report: {
            kind: "reported" as const,
            amountPeriod: "cumulative" as const,
            amount: multiUnitExamples.noDollarsCredits.amount,
            unit: multiUnitExamples.noDollarsCredits.unit,
            age: multiUnitExamples.noDollarsCredits.age,
            basis: "estimated" as const,
          },
          todayAmount: multiUnitExamples.noDollarsCredits.todayAmount,
          dailyAmounts: amounts(multiUnitExamples.noDollarsCreditsDaily),
        },
      ]
    : []),
];

export const storyAgentSpendCorrection: AgentSpendRecord[] = records.map(
  (record): AgentSpendRecord =>
    record.id === "scout" && "reportAgeMinutes" in record
      ? {
          ...record,
          dailyAmounts: amounts(multiUnitExamples.correctionDaily),
        }
      : record,
);

export const storyAgentSpendOlderInterval: AgentSpendRecord[] = records.map(
  (record): AgentSpendRecord =>
    record.id === "quill" && "reportAgeMinutes" in record
      ? {
          ...record,
          report: {
            ...record.report,
            amount: multiUnitExamples.olderInterval.amount,
            amountPeriod: "cumulative",
          },
          todayAmount: 0,
          dailyAmounts: undefined,
          knownIntervals: [multiUnitExamples.olderInterval],
        }
      : record,
);

export const storyAgentSpendStoppedTwoUnits: AgentSpendRecord[] = tideRecord
  ? multiUnitExamples.stoppedTwoUnits.map((entry) => ({
      id: entry.id,
      agentId: "tide",
      unit: entry.unit,
      asOf: entry.asOf,
      spaceId: tideRecord.spaceId,
      agent: tideRecord.agent,
      agentHref: tideRecord.agentHref,
      report: {
        kind: "stopped" as const,
        lastReported: entry.lastReported,
        age: entry.age,
      },
      lastReportedDayId: entry.lastReportedDayId,
      dailyAmounts: amounts(entry.daily),
    }))
  : [];
