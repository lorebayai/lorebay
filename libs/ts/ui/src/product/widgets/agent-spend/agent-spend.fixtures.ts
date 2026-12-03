import { world } from "../../story-data/world";
import type {
  AgentSpendInterval,
  AgentSpendProps,
  AgentSpendRecord,
} from "./agent-spend";

const days = world.spend.map(({ d }, index) => ({
  id: `2026-11-${String(index + 8).padStart(2, "0")}`,
  label: d,
}));

const scout = [
  13.2, 16.6, 12.6, 16.7, 33.6, 10, 7.3, 16.7, 17.8, 24.4, 16.9, 20, 15,
];
const quill = [
  6.1, 10.4, 4.3, 7.3, 1, 1.5, 1.6, 8.9, 10.5, 11.2, 9.8, 10.5, 9.9,
];
const tide = world.spend
  .slice(0, 10)
  .map(
    ({ v }, index) =>
      Math.round((v - (scout[index] ?? 0) - (quill[index] ?? 0)) * 100) / 100,
  );

function amounts(values: readonly number[]) {
  return Object.fromEntries(
    days
      .slice(0, values.length)
      .map(({ id }, index) => [id, values[index] ?? 0]),
  );
}

const reports = {
  scout: {
    report: { kind: "reported", amount: 16.4, age: "12 min", basis: "metered" },
    reportAgeMinutes: 12,
    dailyAmounts: amounts(scout),
  },
  quill: {
    report: { kind: "reported", amount: 21.7, age: "1 h", basis: "estimated" },
    reportAgeMinutes: 60,
    dailyAmounts: amounts(quill),
  },
  harbor: {
    report: { kind: "subscription" },
  },
  tide: {
    report: { kind: "stopped", lastReported: "Nov 17", age: "4 d" },
    lastReportedDayId: "2026-11-17",
    dailyAmounts: amounts(tide),
  },
} as const;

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

const scoutInterval: AgentSpendInterval = {
  id: "scout-nov-9-11",
  amount: 30,
  from: { dayId: "2026-11-09", label: "Mon 16:00" },
  to: { dayId: "2026-11-11", label: "Wed 09:00" },
};

const quillInterval: AgentSpendInterval = {
  id: "quill-nov-16",
  amount: 30,
  from: { dayId: "2026-11-16", label: "Mon 16:00" },
};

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
        from: { dayId: "2026-11-06", label: "Fri 16:00" },
        to: { dayId: "2026-11-09", label: "Mon 09:00" },
      },
    ],
  }));

export const storyAgentSpendWorstCase = [
  {
    id: "reconciliation",
    spaceId: "ops",
    agent: { name: "Reconciliation helper for EMEA" },
    report: { kind: "reported", amount: 1240000, age: "1 min" },
    reportAgeMinutes: 1,
  },
  {
    id: "transfer",
    spaceId: "ops",
    agent: { name: "Überweisung an Müller GmbH" },
    report: { kind: "reported", amount: 41.2, age: "3 h" },
    reportAgeMinutes: 180,
    dailyAmounts: { "2026-11-20": 41.2 },
  },
  {
    id: "invoices",
    spaceId: "ops",
    agent: { name: "請求書の確認" },
    report: { kind: "reported", amount: 0, age: "2 h" },
    reportAgeMinutes: 120,
  },
] satisfies readonly AgentSpendRecord[];
