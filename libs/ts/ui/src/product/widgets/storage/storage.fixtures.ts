import {
  storageParts,
  nearLimitParts,
  worstStorageParts,
  reconciliationSpace,
} from "../../story-data/work-examples";
import { space, world } from "../../story-data/world";
import type { StorageBreakdown, StorageProps, StorageWeek } from "./storage";

const today = Date.UTC(2026, 10, 21);
const weekMs = 7 * 24 * 60 * 60 * 1000;
const weekLabel = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
const opsSpace = space("research");
if (!opsSpace) throw new Error("The storage breakdown needs a sample space.");

function week(offset: number, gb: number): StorageWeek {
  const date = new Date(today + offset * weekMs);
  return { id: date.toISOString(), label: weekLabel.format(date), gb };
}

const ops: StorageBreakdown = {
  spaceIds: [opsSpace.id],
  label: opsSpace.name,
  totalGb: 180,
  parts: storageParts,
};

export const storyStorageInput = {
  orgName: world.org.name,
  usage: world.storage,
  breakdowns: [{ ...ops, spaceIds: [] }, ops],
  projection: {
    recorded: Array.from({ length: 12 }, (_, index) =>
      week(index - 11, world.storage.usedGb + 3 * (index - 11)),
    ),
    projected: Array.from({ length: 12 }, (_, index) =>
      week(index + 1, world.storage.usedGb + 3 * (index + 1)),
    ),
    perWeekGb: 3,
  },
  seeAll: { href: `/spaces/${opsSpace.id}/files` },
} satisfies StorageProps;

export const storyStorageInOps = {
  ...storyStorageInput,
  spaceId: opsSpace.id,
} satisfies StorageProps;

export const storyStorageNearLimit = {
  usage: { usedGb: 412, limitGb: 500 },
  projection: undefined,
  breakdowns: [
    {
      ...ops,
      totalGb: 370,
      parts: storageParts.map((part, index) => ({
        ...part,
        gb: nearLimitParts[index] ?? 0,
      })),
    },
  ],
} satisfies Partial<StorageProps>;

export const storyStorageNoLimit = {
  usage: { usedGb: ops.totalGb },
  breakdowns: [
    { ...ops, parts: storageParts.filter(({ id }) => id !== "other") },
  ],
  projection: undefined,
} satisfies Partial<StorageProps>;

export const storyStoragePastLimit = {
  usage: { usedGb: 523.4, limitGb: 500 },
  projection: undefined,
  breakdowns: [
    {
      ...ops,
      label: world.worstCase.org.name,
      totalGb: 481.4,
      parts: world.storage.longNameParts.map((part, index) => ({
        ...part,
        gb: [300, 136.4, 45, 42][index] ?? 0,
      })),
    },
  ],
} satisfies Partial<StorageProps>;

export const storyStorageWorstCase = {
  usage: { usedGb: 99812.4, limitGb: 100000 },
  projection: undefined,
  breakdowns: [
    {
      ...ops,
      label: reconciliationSpace.name,
      totalGb: 99812.4,
      parts: storageParts.map((part, index) => ({
        ...part,
        gb: worstStorageParts[index] ?? 0,
      })),
    },
  ],
} satisfies Partial<StorageProps>;
