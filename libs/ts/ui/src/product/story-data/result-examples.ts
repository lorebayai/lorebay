import { recentWork, scenarioGoals } from "./work-examples";
import { scenarioAgents } from "./scenario-cast";
import { world } from "./world";

type StoryReview =
  | { review: "to-review"; waitsOn: string }
  | { review: "accepted" | "returned"; reviewedBy: string; reviewedOn: string };

export type StoryResultData = {
  taskKey: string;
  title: string;
  agent: string;
  goal: string;
  space?: string;
  file: string;
  kind: string;
  facts: string;
  age: string;
  ageMinutes: number;
} & StoryReview;

export const deliveredResults: readonly StoryResultData[] = [
  {
    taskKey: "T-44",
    title: "Merge discount rules",
    agent: "Quill",
    goal: "Crew pricing page",
    file: "pricing-sheet.csv",
    kind: "CSV",
    facts: "48 rows · 6 columns",
    review: "to-review",
    waitsOn: world.me.name,
    age: "3 h",
    ageMinutes: 180,
  },
  {
    taskKey: "T-43",
    title: "Refund macro",
    agent: "Harbor",
    goal: "Refund policy refresh",
    space: "ops",
    file: "refund-macro.md",
    kind: "Markdown",
    facts: "1 page",
    review: "to-review",
    waitsOn: world.me.name,
    age: "8 h",
    ageMinutes: 480,
  },
  {
    taskKey: "T-40",
    title: "New support macros",
    agent: "Tide",
    goal: "Refund policy refresh",
    space: "ops",
    file: "support-macros.md",
    kind: "Markdown",
    facts: "12 macros",
    review: "to-review",
    waitsOn: "Miles Carter",
    age: "1 d",
    ageMinutes: 1440,
  },
  {
    taskKey: "T-39",
    title: "Coupon export",
    agent: "Quill",
    goal: "Crew pricing page",
    file: "coupon-export.csv",
    kind: "CSV",
    facts: "212 rows · 4 columns",
    review: "to-review",
    waitsOn: "Priya Nair",
    age: "1 d",
    ageMinutes: 1500,
  },
  {
    taskKey: "T-37",
    title: "November invoice match",
    agent: "Scout",
    goal: "Vendor payments",
    file: "november-match.xlsx",
    kind: "Sheet",
    facts: "1,240 rows · 9 columns",
    review: "to-review",
    waitsOn: "Dana Brooks",
    age: "2 d",
    ageMinutes: 2880,
  },
  {
    taskKey: "T-31",
    title: "Holiday support rota",
    agent: "Tide",
    goal: "Holiday support rota",
    space: "ops",
    file: "holiday-rota.xlsx",
    kind: "Sheet",
    facts: "6 people · 5 weeks",
    review: "accepted",
    reviewedBy: world.me.name,
    reviewedOn: "Nov 19",
    age: "2 d",
    ageMinutes: 2900,
  },
  {
    taskKey: "T-32",
    title: "Second interview notes",
    agent: "Tide",
    goal: "Customer interview round",
    file: "interview-notes.md",
    kind: "Markdown",
    facts: "3 interviews",
    review: "accepted",
    reviewedBy: world.me.name,
    reviewedOn: "Nov 18",
    age: "3 d",
    ageMinutes: 4320,
  },
  {
    taskKey: "T-34",
    title: "Refund macros in replies",
    agent: "Harbor",
    goal: "Refund policy refresh",
    space: "ops",
    file: "sampled-replies.pdf",
    kind: "PDF",
    facts: "10 replies",
    review: "accepted",
    reviewedBy: "Miles Carter",
    reviewedOn: "Nov 18",
    age: "3 d",
    ageMinutes: 4400,
  },
  {
    taskKey: "T-33",
    title: "Queue cleanup",
    agent: "Harbor",
    goal: "Refund policy refresh",
    space: "ops",
    file: "queue-export.csv",
    kind: "CSV",
    facts: "318 rows · 7 columns",
    review: "accepted",
    reviewedBy: "Miles Carter",
    reviewedOn: "Nov 17",
    age: "4 d",
    ageMinutes: 5760,
  },
  {
    taskKey: "T-19",
    title: "Crew FAQ and emails",
    agent: "Harbor",
    goal: "Crew launch",
    file: "crew-faq.md",
    kind: "Markdown",
    facts: "2 pages",
    review: "to-review",
    waitsOn: "Elena Ortiz",
    age: "1 d",
    ageMinutes: 1440,
  },
  {
    taskKey: "T-36",
    title: "Partner call script",
    agent: "Harbor",
    goal: "Crew launch",
    file: "partner-call-script.md",
    kind: "Markdown",
    facts: "2 pages",
    review: "to-review",
    waitsOn: "Miles Carter",
    age: "5 d",
    ageMinutes: 7200,
  },
  {
    taskKey: "T-30",
    title: "Discount rule draft",
    agent: "Quill",
    goal: "Crew pricing page",
    file: "discount-rules.md",
    kind: "Markdown",
    facts: "1 page",
    review: "returned",
    reviewedBy: "Priya Nair",
    reviewedOn: "Nov 14",
    age: "7 d",
    ageMinutes: 10080,
  },
];

export const earlierResultArrivals = {
  research: "10021011001201001021010",
  crew: "00100100010010000101100",
  ops: "01001000100001001001010",
};

export const resultScenarios = {
  novemberInvoices: {
    taskKey: "T-1210",
    title:
      "Überweisung an Müller GmbH: November invoices 4410 to 4480, every credit note matched",
    agent: scenarioAgents.emea.name,
    goal: scenarioGoals.reconciliation.title,
    spaceId: scenarioGoals.reconciliation.spaceId,
    file: { name: "emea.zip", kind: "ZIP", facts: "1,240,000 rows" },
  },
  emeaClose: {
    taskKey: "T-1208",
    title: scenarioGoals.emeaClose.title,
    agent: scenarioAgents.emea.name,
    file: { kind: "ZIP", facts: "14 files · 2.4 GB" },
    goal: {
      id: scenarioGoals.emeaClose.id,
      name: scenarioGoals.emeaClose.title,
    },
    spaceId: scenarioGoals.emeaClose.spaceId,
    ageMinutes: 48_960,
  },
  invoiceReview: {
    taskKey: "T-1207",
    title: "請求書の確認",
    agent: "Quill",
    file: { kind: "CSV", facts: "3 rows" },
    goal: { id: scenarioGoals.invoice.id, name: scenarioGoals.invoice.title },
    spaceId: "crew",
    ageMinutes: 4,
  },
  mullerTransfer: {
    taskKey: "T-1206",
    title: "Überweisung an Müller GmbH",
    agent: "Scout",
    file: { kind: "Sheet", facts: "1,240 rows" },
    goal: { id: recentWork.goal.key, name: recentWork.goal.name },
    spaceId: "ops",
    ageMinutes: 12_960,
  },
} as const;

const extraResultGoals = [
  {
    id: "refund-policy-refresh",
    name: "Refund policy refresh",
    spaceId: "ops",
  },
  { id: "holiday-support-rota", name: "Holiday support rota", spaceId: "ops" },
] as const;

export function resultGoal(name: string, spaceId: string) {
  const canonical = world.goals.find(
    (goal) => goal.name === name && goal.space === spaceId,
  );
  if (canonical) return { id: canonical.key, name: canonical.name };
  const sample = extraResultGoals.find(
    (goal) => goal.name === name && goal.spaceId === spaceId,
  );
  if (!sample)
    throw new Error("The result requires a goal in its sample space.");
  return { id: sample.id, name: sample.name };
}
