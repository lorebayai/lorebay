import { agent, person, world } from "../../story-data/world";
import type { LinkCardProps } from ".";

const harbor = agent("harbor");
const scout = agent("scout");

export const pullRequest = {
  link: {
    title: 'PR #88 "Refund cap at $500"',
    source: "GitHub",
    kind: "Pull request",
    host: "github.com",
    href: "https://github.com/example/partner-refunds/pull/88",
  },
  agent: {
    name: harbor?.name ?? "Harbor",
    tone: "tint-3",
    harness: harbor?.harness,
  },
  recordedFor: world.me.first,
  recordedAt: "Nov 18, 10:31 AM",
  version: { kind: "recorded", commit: "4f2c9e1", state: "open" },
  access: "Rowanfield's GitHub members · ask Elena",
  summary: "Adds the per-order cap and the EU VAT rule.",
  evidence: {
    check: "Batch total ok",
    copy: { asOf: "Nov 18, 10:30 AM", href: "#saved-check-copy" },
  },
} satisfies LinkCardProps;

export const liveDocument = {
  link: {
    title: "Refund policy (draft)",
    source: "Google Docs",
    kind: "Document",
    host: "docs.google.com",
    href: "https://docs.google.com/document/d/example-refund-policy/edit",
  },
  agent: {
    name: scout?.name ?? "Scout",
    tone: "tint-2",
    harness: scout?.harness,
  },
  recordedFor: "Dana",
  recordedAt: "Oct 2",
  version: { kind: "live", statusAsOf: "Oct 2", statusAge: "50 days ago" },
  access: "restricted · ask Dana",
  reports: {
    people: [
      { id: person("miles")?.id ?? "miles", name: "Miles" },
      { id: person("alex")?.id ?? "alex", name: "Alex" },
    ],
    dates: ["Nov 17", "Nov 18"],
  },
} satisfies LinkCardProps;

/** Recorded with GitHub's name at another host, which keeps the link glyph. */
export const recordedAsGitHub = {
  title: "Refund cap notes",
  source: "GitHub",
  kind: "Issue",
  host: "example.com",
  href: "https://example.com/partner-refunds/notes",
} satisfies LinkCardProps["link"];

const longTitle =
  "Refunds for partner orders shipped outside the EU before the holiday cutoff";
const longAgent = {
  ...liveDocument.agent,
  name: "Accounts-Payable-Reconciler-West",
  tone: "tint-1",
} as const;
const longRecipient = "Aleksandra Wiśniewska-Kowalczyk";
const longHost = "northwind-industries-holdings-international.sharepoint.com";

export const longPullRequest = {
  ...pullRequest,
  link: {
    ...pullRequest.link,
    title:
      'PR #12840 "Cap refunds for partner orders shipped outside the EU before the holiday cutoff at $9,999.99"',
    href: "https://github.com/example/partner-refunds/pull/12840",
  },
  agent: longAgent,
  recordedFor: longRecipient,
  recordedAt: "Nov 2, 11:59 PM",
  version: { kind: "recorded", commit: "4f2c9e1a7d03", state: "merged" },
  access: "Rowanfield's GitHub members · ask Aleksandra",
  summary:
    "Adds a per-order cap for every partner region, moves the EU VAT rule into one place, and backfills 1,284 orders shipped before the cutoff.",
  evidence: {
    check: "Every partner refund under the cap",
    copy: { asOf: "Nov 2, 11:58 PM", href: "#saved-check-copy" },
  },
} satisfies LinkCardProps;

export const longDocument = {
  ...liveDocument,
  link: {
    title: `${longTitle} (draft, do not share outside Northwind)`,
    source: "SharePoint",
    kind: "Document",
    host: longHost,
    href: `https://${longHost}/sites/refunds`,
  },
  agent: longAgent,
  recordedFor: longRecipient,
  recordedAt: "Aug 3",
  version: { kind: "live", statusAsOf: "Aug 3", statusAge: "110 days ago" },
  access: "restricted · ask Aleksandra",
  reports: {
    people: [
      ...liveDocument.reports.people,
      { id: person("priya")?.id ?? "priya", name: "Priya" },
      { id: person("dana")?.id ?? "dana", name: "Dana" },
    ],
    additionalCount: 37,
    dates: ["Nov 3", "Nov 18"],
    dateRange: true,
  },
} satisfies LinkCardProps;
