import { otherKnowledge } from "./knowledge-examples";
import { scenarioAgents, scenarioPeople } from "./scenario-cast";
import { scenarioGoals } from "./work-examples";
import { person, world } from "./world";

export const crewPreviewFolder = {
  id: "crew-launch-preview-folder",
  spaceId: "crew",
  title: "Crew launch preview folder",
  source: "Google Drive",
} as const;

function member(id: string) {
  const match = person(id);
  if (!match) throw new Error("The access example requires a named member.");
  return { name: match.name, initials: match.initial };
}

function check(goalKey: string, checkKey: string) {
  const goal = world.goals.find(({ key }) => key === goalKey);
  const match = goal?.checks.find(({ key }) => key === checkKey);
  if (!goal || !match)
    throw new Error("The access example requires a sample goal check.");
  return {
    goalId: `${goal.space}-${goal.key}`,
    checkId: match.key,
    key: match.key,
  };
}

export const accessLinks = [
  {
    ...crewPreviewFolder,
    name: crewPreviewFolder.title,
    access: "reported",
    reporter: member("miles"),
    contact: member("elena"),
    date: "2026-11-18",
    backingCheck: check("G-1", "C-2"),
  },
  {
    id: "support-rota",
    spaceId: "research",
    name: "Support rota sheet",
    source: "Google Sheets",
    access: "reported",
    reporter: member("priya"),
    contact: member("miles"),
    date: "2026-11-16",
  },
  {
    id: "customer-interview-notes",
    spaceId: "research",
    name: "Customer interview notes",
    source: "Notion",
    access: "unknown",
    date: "2026-11-12",
    backingCheck: check("G-3", "C-2"),
  },
  {
    id: "refund-approvals",
    spaceId: "research",
    name: "Refund approvals log",
    source: "Google Sheets",
    access: "reported",
    reporter: member("miles"),
    contact: member("dana"),
    date: "2026-11-10",
  },
  {
    id: "carrier-claims",
    spaceId: "research",
    name: "Carrier claims portal",
    source: "Web",
    access: "unknown",
    date: "2026-11-09",
  },
  {
    id: "supplier-price-list",
    spaceId: "research",
    name: "Supplier price list",
    source: "Google Drive",
    access: "reported",
    reporter: member("priya"),
    contact: member("alex"),
    date: "2026-11-06",
  },
  {
    id: "interview-loop",
    spaceId: "research",
    name: "Interview loop board",
    source: "Notion",
    access: "reported",
    reporter: member("miles"),
    contact: member("elena"),
    date: "2026-11-04",
  },
  {
    id: "returns-survey",
    spaceId: "research",
    name: "Returns survey results",
    source: "Google Drive",
    access: "unknown",
    date: "2026-11-02",
  },
] as const;

export const worstAccessLinks = [
  {
    id: "vendor-bank-statements",
    spaceId: "ops",
    name: "Überweisung an Müller GmbH: Kontoauszüge Oktober bis Dezember 2026, alle Konten und Unterkonten",
    source: "Google Drive",
    access: "reported",
    reporter: scenarioPeople.bartholomew,
    contact: member("dana"),
    date: "2026-11-20",
    backingCheck: {
      goalId: "vendor-reconciliation",
      checkId: "C-12",
      key: "C-12",
    },
  },
  {
    id: "invoice-review",
    spaceId: "research",
    name: "請求書の確認",
    source: "Notion",
    access: "unknown",
    date: "2026-11-19",
  },
  {
    id: "x",
    spaceId: "research",
    name: "x",
    source: "Web",
    access: "reported",
    reporter: member("priya"),
    contact: member("elena"),
    date: "2026-11-18",
  },
  ...Array.from({ length: 117 }, (_, i) => ({
    id: `vendor-statement-${String(i + 1)}`,
    spaceId: "research",
    name: `Vendor statement ${String(i + 1)}`,
    source: "Google Drive",
    access: "reported" as const,
    reporter: member("miles"),
    contact: member("dana"),
    date: "2026-11-01",
  })),
] as const;

export const checkEvidence = [
  {
    goalId: "crew-G-1",
    checkId: "C-1",
    state: "verified",
    name: "partner-list.pdf",
    kind: "file",
    version: "v2",
  },
  {
    goalId: "crew-G-1",
    checkId: "C-2",
    state: "reported",
    name: crewPreviewFolder.title,
    kind: "link",
  },
  {
    goalId: "crew-G-1",
    checkId: "C-3",
    state: "verified",
    name: "send-log.csv",
    kind: "file",
    version: "v1",
    showVerified: false,
  },
  { goalId: "crew-G-1", checkId: "C-4", state: "missing" },
  {
    goalId: "research-G-2",
    checkId: "C-1",
    state: "newer",
    name: "weekly-report.pdf",
    kind: "file",
    verifiedVersion: "v2",
    newerVersion: "v3",
  },
  {
    goalId: "research-G-2",
    checkId: "C-2",
    state: "verified",
    name: "queue-export.csv",
    kind: "file",
    version: "v1",
  },
  {
    goalId: "research-G-2",
    checkId: "C-3",
    state: "verified",
    name: "sampled-replies.pdf",
    kind: "file",
    version: "v1",
  },
  {
    goalId: "research-G-3",
    checkId: "C-1",
    state: "copy",
    name: "Job post",
    kind: "link",
    copiedAsOf: "Nov 3",
  },
  {
    goalId: "research-G-3",
    checkId: "C-2",
    state: "unknown",
    name: "Hiring scorecard",
    kind: "link",
  },
  {
    goalId: "research-G-3",
    checkId: "C-3",
    state: "newer",
    name: "interview-notes.md",
    kind: "file",
    verifiedVersion: "v1",
    newerVersion: "v2",
  },
  {
    goalId: "research-G-3",
    checkId: "C-4",
    state: "verified",
    name: "interview-notes.md",
    kind: "file",
    version: "v2",
  },
] as const;

export const checkAccessReports = [
  {
    goalId: "crew-G-1",
    checkId: "C-2",
    reporter: { name: person("Miles Carter")?.name ?? "Miles Carter" },
    ask: { name: person("Elena Ortiz")?.name ?? "Elena Ortiz" },
  },
] as const;

export const reconciliationEvidence = {
  goal: scenarioGoals.reconciliation,
  deadline: "2026-12-31",
  statement: {
    id: "november-statements",
    title:
      "Überweisung an Müller GmbH, Kontoauszug November 2026, alle Konten.pdf",
    spaceId: scenarioGoals.reconciliation.spaceId,
    pages: "212 pages",
    verifiedVersion: "v12",
    newerVersion: "v13",
  },
  bank: { id: "vendor-bank-portal", title: "Bank portal" },
  checks: [
    {
      id: "C-12",
      state: "says",
      by: scenarioAgents.emea.name,
      text: "Every vendor invoice from the October and November batches is matched to a payment, a credit note or a written reason, and each reason names who approved it",
    },
    { id: "C-3", state: "failed", by: "Dana Brooks", text: "請求書の確認" },
    {
      id: "C-1",
      state: "passed",
      by: "Priya Nair",
      text: "Überweisung an Müller GmbH bestätigt",
    },
  ],
} as const;

export const pinnedScenarios = {
  invoice: otherKnowledge.crewInvoiceCheck,
  creditNotes: {
    id: "match-credit-notes",
    title: "Match every credit note",
    spaceId: scenarioGoals.reconciliation.spaceId,
    agent: scenarioAgents.emea.name,
    summary: "Matched 1,240,000 of 1,240,000 rows",
  },
  shortLink: {
    id: "short-open-reference",
    title: "x",
    spaceId: "research",
    source: "Google Drive",
  },
  exports: {
    id: "emea-exports",
    title:
      "Reconciliation helper for EMEA, every export, October to December.zip",
    spaceId: "research",
  },
} as const;
