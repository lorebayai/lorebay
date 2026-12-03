import { space, world } from "../../story-data/world";
import type {
  KnowledgeHealthCoreCounts,
  KnowledgeHealthProps,
} from "./knowledge-health";

const ops = space("research");
if (!ops) throw new Error("The health counts need a sample space.");

function knowledgeTitle(title: string) {
  const entry = world.knowledge.find((entry) => entry.title === title);
  if (!entry)
    throw new Error("The health flags need sample knowledge entries.");
  return entry.title;
}

export const noKnowledgeHealthFlags: KnowledgeHealthCoreCounts = {
  changesWaiting: 0,
  brokenLinks: 0,
  reviewDatesPassed: 0,
};

export const storyKnowledgeHealthInput = {
  space: { id: ops.id, name: ops.name },
  counts: { changesWaiting: 3, brokenLinks: 2, reviewDatesPassed: 1 },
  driftCounts: { changedSinceMarkedUpToDate: 1, orphaned: 0, unused: 2 },
  folders: [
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
    { id: "hiring", name: "Hiring", counts: noKnowledgeHealthFlags },
  ],
  waits: {
    today: 2,
    oneToThreeDays: 1,
    fourToSevenDays: 0,
    older: 0,
  },
  oldest: "1 d",
  entries: [
    {
      id: "refund-policy",
      path: `Support › ${knowledgeTitle("Refund policy")}`,
      flag: "change",
      reads: 41,
    },
    {
      id: "onboarding-checklist",
      path: `Partners › ${knowledgeTitle("Interviewer checklist")}`,
      flag: "change",
      reads: 27,
    },
    {
      id: "partner-kit",
      path: "Partners › Crew launch preview",
      flag: "broken",
      reads: 22,
      linkCount: 2,
    },
    {
      id: "macros-index",
      path: "Support › Macros index",
      flag: "broken",
      reads: 18,
      linkCount: 1,
    },
    {
      id: "partner-pricing",
      path: "Partners › Partner pricing",
      flag: "review-passed",
      reads: 15,
      reviewSince: "Nov 1",
    },
    {
      id: "returns-window",
      path: "Support › Returns window",
      flag: "change",
      reads: 12,
    },
  ],
} satisfies Partial<KnowledgeHealthProps>;

export const storyKnowledgeHealthWorstCase = {
  ...storyKnowledgeHealthInput,
  counts: { changesWaiting: 1, brokenLinks: 140, reviewDatesPassed: 1 },
  driftCounts: { changedSinceMarkedUpToDate: 0, orphaned: 0, unused: 41 },
  folders: [
    {
      id: "emea-close",
      name: "EMEA month-end close and vendor reconciliation for the Rotterdam office",
      counts: { changesWaiting: 0, brokenLinks: 139, reviewDatesPassed: 0 },
    },
    {
      id: "invoice-review",
      name: "請求書の確認",
      counts: { changesWaiting: 0, brokenLinks: 1, reviewDatesPassed: 1 },
    },
    {
      id: "vendor-transfer",
      name: "Überweisung an Müller GmbH",
      counts: { changesWaiting: 1, brokenLinks: 0, reviewDatesPassed: 0 },
    },
  ],
  waits: undefined,
  oldest: "34 d",
  entries: [],
} satisfies KnowledgeHealthProps;
