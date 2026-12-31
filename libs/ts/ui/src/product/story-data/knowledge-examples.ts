import { scenarioAgents } from "./scenario-cast";
import { world } from "./world";

function knowledgeTitle(title: string) {
  const entry = world.knowledge.find((entry) => entry.title === title);
  if (!entry)
    throw new Error("The health flags need sample knowledge entries.");
  return entry.title;
}

export const knowledgeFolders = [
  {
    id: "support",
    name: "Support",
    counts: { changesWaiting: 2, brokenLinks: 1, reviewDatesPassed: 0 },
  },
  {
    id: "partners",
    name: "Partners",
    counts: { changesWaiting: 1, brokenLinks: 1, reviewDatesPassed: 1 },
  },
  {
    id: "hiring",
    name: "Hiring",
    counts: { changesWaiting: 0, brokenLinks: 0, reviewDatesPassed: 0 },
  },
] as const;

export const researchKnowledgeFlags = [
  {
    id: "refund-response-checklist",
    path: "Support › Refund response checklist",
    href: "/team/research/knowledge/support/refund-response-checklist",
    flag: "change",
    reads: 41,
  },
  {
    id: "interviewer-checklist",
    path: `Partners › ${knowledgeTitle("Interviewer checklist")}`,
    href: "/team/research/knowledge/partners/interviewer-checklist",
    flag: "change",
    reads: 27,
  },
  {
    id: "interview-board",
    path: "Partners › Interview loop board",
    href: "/team/research/knowledge/partners/interview-loop-board",
    flag: "broken",
    reads: 22,
    linkCount: 2,
  },
  {
    id: "macros-index",
    path: "Support › Macros index",
    href: "/team/research/knowledge/support/macros-index",
    flag: "broken",
    reads: 18,
    linkCount: 1,
  },
  {
    id: "partner-pricing",
    path: "Partners › Partner pricing",
    href: "/team/research/knowledge/partners/partner-pricing",
    flag: "review-passed",
    reads: 15,
    reviewDate: "2026-11-01",
    reviewSince: "Nov 1",
  },
  {
    id: "return-exceptions",
    path: "Support › Return exceptions",
    href: "/team/research/knowledge/support/return-exceptions",
    flag: "change",
    reads: 12,
  },
] as const;

export const otherKnowledge = {
  returnsWindow: { title: "Returns window", spaceId: "ops" },
  paymentTerms: { title: "Payment terms", spaceId: "ops" },
  vendorMaster: {
    title: "Vendor master data for every EMEA supplier of the Rotterdam office",
    spaceId: "ops",
  },
  mullerReview: {
    id: "muller-payment-evidence",
    title: "Überweisung an Müller GmbH",
    spaceId: "ops",
  },
  invoiceReview: {
    id: "japanese-invoice-check-summary",
    title: "請求書の確認",
    spaceId: "ops",
  },
  crewInvoiceCheck: {
    id: "invoice-check",
    title: "請求書の確認",
    spaceId: "crew",
  },
} as const;

export const knowledgeBatchSamples = [
  {
    id: "harbor-refund-policy",
    proposer: "Harbor",
    spaceId: "ops",
    waitingOn: world.me.name,
    changeCount: 2,
    entryTitles: [
      knowledgeTitle("Refund policy"),
      otherKnowledge.returnsWindow.title,
    ],
    age: "2 h",
    ageMinutes: 120,
    canReview: true,
  },
  {
    id: "tide-onboarding-checklist",
    proposer: "Tide",
    spaceId: "research",
    waitingOn: world.me.name,
    changeCount: 1,
    entryTitles: [knowledgeTitle("Interviewer checklist")],
    age: "1 d",
    ageMinutes: 1440,
    canReview: true,
  },
  {
    id: "quill-crew-plan-limits",
    proposer: "Quill",
    spaceId: "crew",
    waitingOn: world.me.name,
    changeCount: 1,
    entryTitles: [knowledgeTitle("Crew plan limits")],
    age: "20 h",
    ageMinutes: 1200,
    canReview: true,
  },
  {
    id: "scout-vendor-list",
    proposer: "Scout",
    spaceId: "ops",
    waitingOn: "Dana Brooks",
    changeCount: 2,
    entryTitles: [
      knowledgeTitle("Vendor list"),
      otherKnowledge.paymentTerms.title,
    ],
    age: "4 d",
    ageMinutes: 5760,
    canReview: false,
  },
] as const;

export const knowledgeDockEntries = [
  {
    id: "refund-policy",
    name: knowledgeTitle("Refund policy"),
    path: "Policies",
    status: "To review",
  },
  {
    id: "vendor-holds",
    name: "Vendor holds",
    path: "Policies",
    status: "Stale",
    due: "Nov 8",
  },
  {
    id: "refund-caps",
    name: "Refund caps",
    path: "Policies › Refunds",
    status: "Stale",
    due: "Nov 14",
  },
  {
    id: "partial-refunds",
    name: "Partial refunds",
    path: "Policies › Refunds",
    status: "Draft",
  },
  {
    id: "returns-window",
    name: otherKnowledge.returnsWindow.title,
    path: "Policies",
    status: "Current",
  },
  {
    id: "escalations",
    name: "Escalations",
    path: "Policies",
    status: "Current",
  },
] as const;

type KnowledgeTreeRecord = {
  id: string;
  title: string;
  children?: readonly KnowledgeTreeRecord[];
  stale?: boolean;
};

const refundNodes = [
  { id: "refund-caps", title: "Refund caps" },
  { id: "partial-refunds", title: "Partial refunds" },
  { id: "chargebacks", title: "Chargebacks" },
] as const;
function policies(
  children: readonly KnowledgeTreeRecord[],
): KnowledgeTreeRecord {
  return {
    id: "policies",
    title: "Policies",
    children: [
      { id: "refunds", title: "Refunds", children },
      { id: "refund-policy", title: knowledgeTitle("Refund policy") },
      { id: "returns-window", title: otherKnowledge.returnsWindow.title },
      { id: "escalations", title: "Escalations" },
      { id: "vendor-holds", title: "Vendor holds", stale: true },
    ],
  };
}
const operationsNotes: KnowledgeTreeRecord = {
  id: "support",
  title: "Support",
  children: [
    { id: "support-macros", title: "Support macros" },
    { id: "tone-of-voice", title: "Tone of voice" },
  ],
};
export const knowledgeTree = {
  standard: [policies(refundNodes), operationsNotes],
  worst: [
    policies([
      {
        id: "eu-orders",
        title: "EU orders",
        children: [
          {
            id: "invoiced",
            title: "Invoiced",
            children: [
              {
                id: "long-name",
                title:
                  "Refund and credit exceptions for partner invoices outside the EU",
                children: [
                  { id: "eu-caps", title: "Refund caps for EU invoices" },
                  { id: "credit-notes", title: "Credit notes", stale: true },
                ],
              },
            ],
          },
        ],
      },
      ...refundNodes,
    ]),
    operationsNotes,
  ],
  empty: [{ id: "policies", title: "Policies", children: [] }],
} satisfies Record<string, readonly KnowledgeTreeRecord[]>;

export const knowledgeStressFolders = [
  {
    id: "emea-close-records",
    name: "EMEA month-end close and vendor reconciliation for the Rotterdam office",
    spaceId: "ops",
  },
  { id: "japanese-invoice-checks", name: "請求書の確認", spaceId: "ops" },
  {
    id: "muller-transfer-notes",
    name: "Überweisung an Müller GmbH",
    spaceId: "ops",
  },
] as const;

export const invoiceKnowledgeProposal = {
  id: "crew-japanese-invoice-proposal",
  title: otherKnowledge.crewInvoiceCheck.title,
  spaceId: otherKnowledge.crewInvoiceCheck.spaceId,
  proposer: "Quill",
  age: "1 d",
} as const;

export const knowledgeStressBatches = [
  {
    id: "vendor-master",
    proposer: scenarioAgents.emea.name,
    spaceId: "ops",
    waitingOn: world.me.name,
    changeCount: 140,
    entryTitles: [
      otherKnowledge.mullerReview.title,
      otherKnowledge.invoiceReview.title,
      otherKnowledge.vendorMaster.title,
    ],
    age: "34 d",
    ageMinutes: 49_000,
    canReview: true,
  },
  {
    id: "vendor-list-other-reviewer",
    proposer: "Scout",
    spaceId: "ops",
    waitingOn: "Dana Brooks",
    changeCount: 1,
    entryTitles: [knowledgeTitle("Vendor list")],
    age: "4 min",
    ageMinutes: 4,
    canReview: false,
  },
] as const;

export const knowledgeDockFolders = ["Policies", "Policies › Refunds"] as const;
