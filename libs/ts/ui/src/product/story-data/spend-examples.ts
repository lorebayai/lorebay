import { scenarioAgents } from "./scenario-cast";
import { world } from "./world";

export const days = world.spend.map(({ d }, index) => ({
  id: `2026-11-${String(index + 8).padStart(2, "0")}`,
  label: d,
}));

export const scout = [
  13.2, 16.6, 12.6, 16.7, 33.6, 10, 7.3, 16.7, 17.8, 24.4, 16.9, 20, 15,
];
export const quill = [
  6.1, 10.4, 4.3, 7.3, 1, 1.5, 1.6, 8.9, 10.5, 11.2, 9.8, 10.5, 9.9,
];
const tide = world.spend
  .slice(0, 10)
  .map(
    ({ v }, index) =>
      Math.round((v - (scout[index] ?? 0) - (quill[index] ?? 0)) * 100) / 100,
  );

export function amounts(values: readonly number[]) {
  return Object.fromEntries(
    days
      .slice(0, values.length)
      .map(({ id }, index) => [id, values[index] ?? 0]),
  );
}

export const reports = {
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

export const scoutInterval = {
  id: "scout-nov-9-11",
  amount: 30,
  from: { dayId: "2026-11-09", label: "Mon 4:00 PM" },
  to: { dayId: "2026-11-11", label: "Wed 9:00 AM" },
};

export const quillInterval = {
  id: "quill-nov-16",
  amount: 30,
  from: { dayId: "2026-11-16", label: "Mon 4:00 PM" },
};

export const worstSpendSamples = [
  {
    id: scenarioAgents.emea.id,
    spaceId: "ops",
    agent: scenarioAgents.emea,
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
] as const;

export const multiUnitExamples = {
  scoutEurDaily: [5, 6, 4, 8, 7.5],
  scoutEur: {
    id: "scout:EUR",
    unit: "EUR",
    asOf: "2026-11-21T11:48:00Z",
    amount: 42.5,
    todayAmount: 12,
    age: "12 min",
  },
  quillQuietEurDaily: [2, 3, 1.5],
  quillQuietEur: {
    id: "quill:EUR",
    unit: "EUR",
    asOf: "2026-11-18T10:00:00Z",
    lastReported: "Nov 18",
    lastReportedDayId: "2026-11-18",
    age: "3 d",
  },
  noDollarsEurDaily: [14, 18.5, 11, -6.5, 22, 19, 15, 12, 20, 17, 16, 13, 18],
  noDollarsEur: {
    id: "scout:EUR",
    unit: "EUR",
    asOf: "2026-11-21T11:48:00Z",
    amount: 198,
    todayAmount: 14.5,
    age: "12 min",
    interval: {
      id: "scout-eur-nov-10-12",
      amount: 9.5,
      from: { dayId: "2026-11-10", label: "Tue 2:00 PM" },
      to: { dayId: "2026-11-12", label: "Thu 9:00 AM" },
    },
  },
  noDollarsCreditsDaily: [10, 12, 9, 11],
  noDollarsCredits: {
    id: "quill:credits",
    unit: "credits",
    asOf: "2026-11-21T10:30:00Z",
    amount: 120,
    todayAmount: 8,
    age: "1 h",
  },
  correctionDaily: [...scout.slice(0, 10), -12.5, 18, 15],
  olderInterval: {
    id: "quill-oct-31-nov-10",
    amount: 24,
    from: { dayId: "2026-10-31", label: "Oct 31, 4:00 PM" },
    to: { dayId: "2026-11-10", label: "Nov 10, 9:00 AM" },
  },
  stoppedTwoUnits: [
    {
      id: "tide:usd",
      unit: "usd",
      asOf: "2026-11-12T09:00:00Z",
      lastReported: "Nov 12",
      lastReportedDayId: "2026-11-12",
      age: "9 d",
      daily: [4, 5, 3, 6],
    },
    {
      id: "tide:EUR",
      unit: "EUR",
      asOf: "2026-11-17T14:00:00Z",
      lastReported: "Nov 17",
      lastReportedDayId: "2026-11-17",
      age: "4 d",
      daily: [2, 3, 4],
    },
  ],
} as const;
