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
