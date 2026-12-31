import {
  knowledgeStressFolders,
  otherKnowledge,
  researchKnowledgeFlags,
} from "../../story-data/knowledge-examples";
import { space } from "../../story-data/world";
import type {
  KnowledgeHealthCoreCounts,
  KnowledgeHealthProps,
} from "./knowledge-health";

const research = space("research");
const stressSpace = space(knowledgeStressFolders[0].spaceId);
if (!research || !stressSpace)
  throw new Error("The health counts need a sample space.");

export const noKnowledgeHealthFlags: KnowledgeHealthCoreCounts = {
  changesWaiting: 0,
  brokenLinks: 0,
  reviewDatesPassed: 0,
};

export const storyKnowledgeHealthInput = {
  space: { id: research.id, name: research.name },
  counts: { changesWaiting: 3, brokenLinks: 2, reviewDatesPassed: 1 },
  driftCounts: { changedSinceMarkedUpToDate: 1, orphaned: 0, unused: 2 },
  entries: researchKnowledgeFlags,
  totalFlagged: researchKnowledgeFlags.length,
} satisfies Partial<KnowledgeHealthProps>;

export const storyKnowledgeHealthTwoEntries = {
  space: { id: research.id, name: research.name },
  counts: { changesWaiting: 0, brokenLinks: 1, reviewDatesPassed: 1 },
  driftCounts: undefined,
  entries: [researchKnowledgeFlags[2], researchKnowledgeFlags[4]],
  totalFlagged: 2,
} satisfies Partial<KnowledgeHealthProps>;

export const storyKnowledgeHealthOneEntry = {
  space: { id: research.id, name: research.name },
  counts: { changesWaiting: 0, brokenLinks: 1, reviewDatesPassed: 0 },
  driftCounts: undefined,
  entries: [researchKnowledgeFlags[2]],
  totalFlagged: 1,
} satisfies Partial<KnowledgeHealthProps>;

export const storyKnowledgeHealthWorstCase = {
  ...storyKnowledgeHealthInput,
  space: { id: stressSpace.id, name: stressSpace.name },
  counts: { changesWaiting: 1, brokenLinks: 140, reviewDatesPassed: 1 },
  driftCounts: { changedSinceMarkedUpToDate: 0, orphaned: 0, unused: 41 },
  totalFlagged: 183,
  entries: [
    {
      id: otherKnowledge.mullerReview.id,
      path: `${knowledgeStressFolders[0].name} › ${otherKnowledge.mullerReview.title}`,
      href: "/team/ops/knowledge/emea-close-records/muller-payment-evidence",
      flag: "broken",
      linkCount: 12,
      reads: 84,
    },
    {
      id: otherKnowledge.invoiceReview.id,
      path: `${knowledgeStressFolders[1].name} › ${otherKnowledge.invoiceReview.title}`,
      href: "/team/ops/knowledge/japanese-invoice-checks/japanese-invoice-check-summary",
      flag: "review-passed",
      reviewDate: "2026-08-14",
      reviewSince: "Aug 14",
      reads: 39,
    },
    {
      id: "vendor-master",
      path: `${knowledgeStressFolders[2].name} › ${otherKnowledge.vendorMaster.title}`,
      href: "/team/ops/knowledge/muller-transfer-notes/vendor-master",
      flag: "change",
      reads: 0,
    },
  ],
} satisfies KnowledgeHealthProps;
