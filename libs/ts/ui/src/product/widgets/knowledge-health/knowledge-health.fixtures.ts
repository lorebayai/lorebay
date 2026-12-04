import {
  knowledgeFolders,
  knowledgeStressFolders,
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
  folders: knowledgeFolders,
  waits: {
    today: 2,
    oneToThreeDays: 1,
    fourToSevenDays: 0,
    older: 0,
  },
  oldest: "1 d",
  entries: researchKnowledgeFlags,
} satisfies Partial<KnowledgeHealthProps>;

export const storyKnowledgeHealthWorstCase = {
  ...storyKnowledgeHealthInput,
  space: { id: stressSpace.id, name: stressSpace.name },
  counts: { changesWaiting: 1, brokenLinks: 140, reviewDatesPassed: 1 },
  driftCounts: { changedSinceMarkedUpToDate: 0, orphaned: 0, unused: 41 },
  folders: [
    {
      ...knowledgeStressFolders[0],
      counts: { changesWaiting: 0, brokenLinks: 139, reviewDatesPassed: 0 },
    },
    {
      ...knowledgeStressFolders[1],
      counts: { changesWaiting: 0, brokenLinks: 1, reviewDatesPassed: 1 },
    },
    {
      ...knowledgeStressFolders[2],
      counts: { changesWaiting: 1, brokenLinks: 0, reviewDatesPassed: 0 },
    },
  ],
  waits: undefined,
  oldest: "34 d",
  entries: [],
} satisfies KnowledgeHealthProps;
