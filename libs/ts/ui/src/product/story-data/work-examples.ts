import { scenarioAgents, scenarioPeople } from "./scenario-cast";
import { person, space, world } from "./world";

function required<T>(sample: T | undefined): T {
  if (!sample) throw new Error("The scenario requires its shared records.");
  return sample;
}

export const reconciliationQuestion =
  "Before we pay anything this month, can you confirm that every vendor invoice in the October and November batches has been matched against its purchase order, that the three disputed Tidewater lines are settled, and that nothing in the EMEA ledger is still marked as pending review?";

export const reconciliationRequest = {
  id: "request-emea-vendor-reconciliation",
  asker: scenarioAgents.emea,
  kind: "Question",
  question: reconciliationQuestion,
  spaceId: "ops",
  age: "4 min",
} as const;

export const weeklyClose = {
  id: "weekly-close",
  title: "Weekly close",
  spaceId: "ops",
  owner: "Dana Brooks",
  ends: ["2026-11-22", "2026-11-29", "2026-12-06", "2026-12-13"],
} as const;

export const scenarioGoals = {
  reconciliation: {
    id: "vendor-reconciliation",
    title:
      "Reconcile every vendor invoice from the October and November batches before the year closes",
    spaceId: "ops",
    owner: "Dana Brooks",
  },
  emeaClose: {
    id: "emea-close",
    title:
      "Quarterly EMEA reconciliation and vendor master data cleanup for the Rotterdam office",
    spaceId: "ops",
    owner: scenarioPeople.bartholomew.name,
  },
  muller: {
    id: "muller-transfer",
    title: "Überweisung an Müller GmbH",
    spaceId: "ops",
    owner: "Dana Brooks",
  },
  invoice: {
    id: "invoice-review",
    title: "請求書の確認",
    spaceId: "crew",
    owner: "Priya Nair",
  },
  holidayRota: {
    id: "holiday-rota",
    title: "Holiday rota 2027",
    owner: "Miles Carter",
  },
} as const;

export const reconciliationSpace = {
  name: "EMEA reconciliation and vendor master data cleanup",
  id: "emea-reconciliation",
  joinCode: "emea-52r",
} as const;

export const reconciliationWork = {
  activity: {
    id: "T-97",
    title: "Reconcile the vendor batches",
    spaceId: scenarioGoals.muller.spaceId,
    agent: scenarioAgents.emea,
    goal: scenarioGoals.muller.title,
  },
  quiet: {
    id: "T-98",
    goal: scenarioGoals.invoice.title,
    spaceId: scenarioGoals.invoice.spaceId,
    agent: "Quill",
  },
  live: {
    id: "T-99",
    title: "Reconciliation helper for EMEA, every vendor batch since October",
    spaceId: "ops",
    agent: "Quill",
  },
} as const;

export const invoiceRequest = {
  id: "invoice-review",
  recipient: "Dana Brooks",
  agent: "Lark",
  spaceId: "crew",
  kind: "Review",
  question: scenarioGoals.invoice.title,
  age: "4 min",
  ageMinutes: 4,
} as const;

export const couponUpdate = {
  id: "crew-pricing-page-coupon-update",
  agent: "Quill",
  space: "crew",
  age: "1 d",
  text: "Old coupons retired. The pricing page check is next.",
} as const;

export const recentWork = {
  goal: required(world.goals.find(({ key }) => key === "G-6")),
  goalSpace: required(space("ops")),
  space: required(space("research")),
  request: required(world.requests.find(({ id }) => id === "r2")),
  requestTitle: "Refund order #4821",
} as const;

export const refundPolicyEntry = required(
  world.knowledge.find(({ title }) => title === "Refund policy"),
);

export const refundKnowledgeRoot = `/${world.org.slug}/${refundPolicyEntry.space}/knowledge`;

export const refundEntryLinks = {
  "partial-refunds": {
    href: `${refundKnowledgeRoot}/policies/refunds/partial-refunds`,
    title: "Policies › Refunds › Partial refunds",
  },
  "refund-caps": {
    href: `${refundKnowledgeRoot}/policies/refunds/refund-caps`,
    title: "Policies › Refunds › Refund caps",
  },
} as const;

export const refundEntries = {
  policy: {
    path: "Policies",
    title: refundPolicyEntry.title,
    summary: "When we refund in full, in part, or not at all.",
  },
  rule: {
    path: "Policies › Refunds",
    title: "Refund caps",
    summary: "The most we refund without a lead.",
  },
  empty: {
    path: "Policies",
    title: "Vendor holds",
    summary: "When we pause a vendor's orders, and who lifts the hold.",
  },
  worst: {
    path: "Policies › Refunds",
    title:
      "Refunds for partner orders shipped outside the EU before the holiday cutoff",
    summary:
      "Which partner orders we refund when they ship outside the EU before the holiday cutoff, and who signs each refund off.",
  },
} as const;

const miles = required(person("miles"));
const dana = required(person("dana"));
export const refundCommentAuthors = { miles, dana } as const;

export function refundCommentSeeds(worst: boolean) {
  const author = worst ? scenarioPeople.bartholomew : miles;
  return [
    {
      id: "refund-cap",
      author,
      age: "1 h",
      text: "Does the $500 cap cover partial refunds too?",
    },
    {
      id: "dana-reply",
      author: dana,
      age: "40 min",
      text: `@${author.name} yes, any refund over $500 needs one of us.`,
    },
  ];
}

export const activeTaskSamples = [
  {
    key: "T-80",
    title: scenarioGoals.muller.title,
    agent: "Harbor",
    spaceId: "ops",
    headline: "Sent 3 of 40",
  },
  {
    key: "T-81",
    title: scenarioGoals.invoice.title,
    agent: "Tide",
    spaceId: "crew",
    headline: "請求書を確認中",
  },
  {
    key: "T-82",
    title: "Match remaining refunds",
    agent: "Harbor",
    spaceId: "research",
    headline: "Matched 2 of 310 orders",
  },
  {
    key: "T-83",
    title: "Crew launch preview v2",
    agent: "Tide",
    spaceId: "crew",
    headline: "Drafting the kit",
  },
  {
    key: "T-84",
    title: "Q4 close",
    agent: "Harbor",
    spaceId: "research",
    headline: "Closing October",
  },
  {
    key: "T-85",
    title: "EU FAQ",
    agent: "Tide",
    spaceId: "research",
    headline: "Translating 12 answers",
  },
  {
    key: "T-86",
    title: "Hero images",
    agent: "Harbor",
    spaceId: "research",
    headline: "Image 4 of 9",
  },
  {
    key: "T-87",
    title: weeklyClose.title,
    agent: "Tide",
    spaceId: weeklyClose.spaceId,
    headline: "Reconciling",
  },
] as const;

export const launchEmail = {
  key: "T-1",
  title: "Draft the launch email",
} as const;

export const devicePairing = {
  code: "KQ7-4M2",
  device: `${world.me.name.split(" ")[0] ?? world.me.name}'s MacBook Pro`,
  asked: "just now",
  account: world.me,
} as const;

export const scenarioBudgetGoals = [
  {
    state: "off",
    space: "research",
    due: "Dec 12",
    name: "Crew launch for the EMEA reseller program, including the Überweisung an Müller GmbH",
    budget: { used: 1240000, cap: 1200000 },
  },
  {
    state: "risk",
    space: "crew",
    due: "Dec 10",
    name: "Q4 audit prep",
    budget: { used: 0, cap: 41.2 },
  },
] as const;

export const scenarioCloseBatches = [
  "2026-11-24",
  "2026-11-28",
  "2026-12-01",
  "2026-12-03",
  "2026-12-09",
].map((due, index) => ({
  id: `close-${String(index + 1)}`,
  title: `Close batch ${String(index + 1)}`,
  due,
}));
export const namesakeViewer = {
  id: "elena-namesake",
  name: ` ${world.me.name} `,
} as const;

export const outcomeSamples = {
  november: {
    id: "november-invoices",
    title:
      "Überweisung an Müller GmbH: November invoices 4410 to 4480, every credit note matched",
    kind: "PDF",
    facts: "212 pages",
  },
  coupon: {
    id: "invoice-review-acceptance",
    title: scenarioGoals.invoice.title,
    kind: "CSV",
    facts: "212 rows",
  },
  extra: [
    { id: "brief", title: "Spring pricing brief" },
    { id: "catalog", title: "Price catalog" },
    { id: "quote", title: "Customer quote" },
  ],
} as const;

export const storageParts = [
  { id: "current", label: "Current files here", gb: 110 },
  { id: "versions", label: "Older versions here", gb: 45 },
  { id: "evidence", label: "Evidence copies here", gb: 25 },
  { id: "other", label: "Other spaces", gb: 20 },
] as const;

export const nearLimitParts = [230, 95, 45, 42] as const;
export const worstStorageParts = [99771.2, 41.2, 0, 0] as const;

export const deletionSpace = {
  name: "Vendor payments",
  slug: "vendor-payments",
  goals: 6,
  tasks: 13,
  entries: 14,
  files: 412,
  members: 8,
  agents: 4,
};
export const longDeletionSpace = {
  name: world.worstCase.org.name,
  slug: world.worstCase.org.slug,
  goals: 0,
  tasks: 312,
  entries: 41,
  files: 1284,
  members: 1284,
  agents: 1,
};
export const deletionOrg = { name: "Pinecrest", slug: "pinecrest" } as const;
const personalTokens = world.tokens.filter(({ space }) => !space).length;
export const rowanfieldTokens = world.tokens.length - personalTokens;
export const personalInventory = [
  { id: "spaces", label: "spaces", value: 2 },
  { id: "goals", label: "goals", value: 5 },
  { id: "files", label: "files", value: 32 },
  { id: "agents", label: "agent", value: 1 },
  { id: "tokens", label: "token", value: personalTokens },
];

export const reviewFiles = [
  "orders-nov.csv",
  "store-export.csv",
  "cap-exceptions.md",
];
export const reviewTitles = [
  "SPRING10 merged into the student rule",
  "WELCOME5 merged into the new-customer rule",
  "SUMMER15 retired",
  "FRIEND20 kept as it is",
  "Rule order fixed on 3 plans",
];
export const refundOrders = Array.from({ length: 18 }, (_, index) => ({
  id: 4800 + index,
  total: `$${(120 + index * 17).toFixed(2)}`,
}));

export const larkDeparture = {
  agentId: "lark",
  returnedTask: "T-68",
  requestsWithdrawn: 1,
} as const;

export const diffReviewTask = {
  key: "T-1284",
  title: "Review the partner refund exception",
} as const;

export const feedActors = ["Scout", "Harbor", "Quill", "Tide"] as const;
export const auditActors = [
  "Alex Novak",
  "Elena Ortiz",
  "Dana Brooks",
] as const;
export function feedPreviewRecord(
  index: number,
  worst: boolean,
  sku: readonly string[],
) {
  const [scout, harbor, quill, tide] = [
    `matched invoice INV-${String(20400 - index)}`,
    `replied to ticket #${String(60200 - index)}${
      worst
        ? " about a refund for the October invoice and a late delivery to Rotterdam"
        : ""
    }`,
    `updated the ${sku[index % sku.length] ?? "Crew"} price`,
    "screened a candidate for Support lead",
  ];
  const position = index % feedActors.length;
  const name = feedActors[position] ?? feedActors[0];
  return { name, event: [scout, harbor, quill, tide][position] };
}
export function auditPreviewRecord(index: number, worst: boolean) {
  const name = auditActors[index % auditActors.length] ?? auditActors[0];
  const personName =
    worst && name === "Elena Ortiz" ? scenarioPeople.maximiliana.name : name;
  const other = worst ? scenarioPeople.maximiliana.name : "Priya Nair";
  const actions = [
    `changed ${other}'s role to Member`,
    `added ${other}`,
    "turned on audit",
    "added Scout to Ops & support",
    "removed a key from Quill",
  ];
  const at = new Date(2026, 10, 21, 9, 14 - index * 47);
  return { name, personName, action: actions[index % actions.length], at };
}

export const refundRequestDetails = [
  "Order #4821 has three items. Two arrived late and one never arrived.",
  "The customer was charged $640.00 on Nov 12 and wrote twice since.",
  "Refunding in full is over the $500 refund cap, so a person has to decide.",
  "A partial refund of $320 covers the two late items and keeps the one that arrived.",
] as const;

const policyAddress = `https://lorebay.example.com${refundKnowledgeRoot}/${refundPolicyEntry.path}`;
const policyPath = refundKnowledgeRoot;
const refundScope = required(space(refundPolicyEntry.space));
export const refundPolicyDetail = {
  title: refundPolicyEntry.title,
  ancestors: [
    {
      label: refundScope.name,
      href: `/${world.org.slug}/${refundPolicyEntry.space}`,
    },
    { label: "Knowledge", href: policyPath },
  ],
  policiesHref: `${policyPath}/policies`,
  shortLink: policyAddress,
  summary: refundEntries.policy.summary,
  readingNote: `Agents read this in full at the start of every session in ${refundScope.name}.`,
  author: refundPolicyEntry.by,
  sponsor: "Miles Carter",
  approver: world.me.name,
  revised: "Nov 20",
  taskKey: "T-41",
  taskAge: refundPolicyEntry.updated,
  neighbors: [
    { title: "Escalations", href: `${policyPath}/escalations` },
    { title: "Returns window", href: `${policyPath}/returns-window` },
  ],
};

export const calendarTransferGoals = Array.from({ length: 9 }, (_, index) => ({
  ...scenarioGoals.muller,
  id: `muller-transfer-${String(index + 1)}`,
  title: `Überweisung ${String(index + 1)} an Müller GmbH`,
}));

export const calendarNamesakeRequest = {
  id: "namesake-vendor-confirmation",
  title: "Confirm the vendor details?",
  asker: "Scout",
  spaceId: "ops",
  recipient: namesakeViewer,
} as const;
