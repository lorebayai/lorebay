import { Icon } from "@lorebay/ui/icon";
import type { EvidenceForChecksProps } from "@lorebay/ui/evidence-for-checks";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import { SampleRows } from "@lorebay/ui/sample-rows";
import {
  HomeStorage,
  shownStorage,
  type StorageProps,
  type StorageUsage,
} from "@lorebay/ui/storage";
import type { WidgetGalleryGroup } from "@lorebay/ui/widget-gallery";
import { Rows } from "@lorebay/ui/widget-content";
import type { WidgetFrameDesktopSize } from "@lorebay/ui/widget-frame";
import { ChevronRight, Link2 } from "lucide-react";
import { isReleased } from "../../../../capabilities";
import { PromptCopyAction } from "../../prompt-copy-action";
import {
  AcceptedLately,
  ByGoal,
  Drafts,
  Kinds,
  LargestFiles,
  RecentFiles,
  SinceYouLookedWidget,
  type AcceptedResult,
  type FileDraft,
  type GoalRow,
  type KindCount,
  type LargestFile,
  type RecentFile,
  type SinceLooked,
} from "./further-widgets";

type FileRow = { id: string; title: string; note?: string; open?: () => void };
export type FileWidgetData = {
  isLead: boolean;
  prompt?: string;
  pins: readonly PinnedRecord[];
  access: readonly FileRow[];
  evidence: Pick<
    EvidenceForChecksProps,
    "goals" | "evidence" | "accessReports"
  >;
  /** Left out where the server gives the reader no storage for this space, or its first read failed. */
  storage?: Pick<
    StorageProps,
    | "orgName"
    | "breakdowns"
    | "projection"
    | "onTrimOlderVersions"
    | "trimDisabled"
  > & { usage: StorageUsage };
  accepted?: readonly AcceptedResult[];
  byGoal?: readonly GoalRow[];
  since?: SinceLooked;
  drafts?: readonly FileDraft[];
  recent?: readonly RecentFile[];
  kinds?: readonly KindCount[];
  largest?: readonly LargestFile[];
};

const galleryQuestions = {
  Outcomes: "Are my goals getting done?",
  "Catch-up": "What changed while I was away?",
  Agents: "What are my agents doing?",
  Shortcuts: "Where do I go next?",
  Upkeep: "Is it sound and within its limits?",
} as const;

export type FurtherFileWidget = {
  id: string;
  title: string;
  group: keyof typeof galleryQuestions;
  description: string;
  size: WidgetFrameDesktopSize;
  gate?: "seen_state" | "recent_files";
};

export const furtherFileWidgets: readonly FurtherFileWidget[] = [
  {
    id: "accepted-lately",
    title: "Accepted lately",
    group: "Outcomes",
    description: "Results accepted in the last 30 days.",
    size: "M",
  },
  {
    id: "by-goal",
    title: "By goal",
    group: "Outcomes",
    description: "Requested files and links by goal.",
    size: "M",
  },
  {
    id: "since-you-looked",
    title: "Since you looked",
    group: "Catch-up",
    description: "New files, versions and verdicts since you last looked.",
    size: "S",
    gate: "seen_state",
  },
  {
    id: "drafts",
    title: "Drafts",
    group: "Agents",
    description: "The latest drafts in working tasks.",
    size: "M",
  },
  {
    id: "recent-files",
    title: "Your recent files",
    group: "Shortcuts",
    description: "Files you opened and files your agents made.",
    size: "M",
    gate: "recent_files",
  },
  {
    id: "kinds",
    title: "Kinds",
    group: "Shortcuts",
    description: "Requested files and links by kind.",
    size: "S",
  },
  {
    id: "largest",
    title: "Largest files",
    group: "Upkeep",
    description: "Stored files by size, versions included.",
    size: "M",
  },
];

export type FileGalleryGroup = Omit<WidgetGalleryGroup, "widgets"> & {
  widgets: readonly Omit<
    WidgetGalleryGroup["widgets"][number],
    "renderPreview"
  >[];
};

export function fileGalleryGroups(
  released: ReadonlySet<string>,
): FileGalleryGroup[] {
  const groups = new Map<string, FileGalleryGroup["widgets"][number][]>();
  for (const entry of furtherFileWidgets) {
    if (entry.gate && !isReleased(entry.gate, released)) continue;
    const widgets = groups.get(entry.group) ?? [];
    groups.set(entry.group, [
      ...widgets,
      {
        id: entry.id,
        title: entry.title,
        description: entry.description,
        defaultSize: entry.size,
      },
    ]);
  }
  return [...groups].map(([group, widgets]) => ({
    id: group,
    title: group,
    question: galleryQuestions[group as keyof typeof galleryQuestions],
    widgets,
  }));
}
export function FileWidgetBody({
  kind,
  content,
  spaceId,
}: {
  kind: string;
  content: FileWidgetData;
  spaceId: string;
}) {
  switch (kind) {
    case "latest":
      return (
        <>
          <SampleRows
            variant="files"
            labels={{ filesNote: "Your agents’ results show here." }}
          />
          {content.prompt && (
            <PromptCopyAction
              text={content.prompt}
              label="Copy a prompt for your agent"
              size="page-action"
              variant="primary"
              fallbackLabel="File prompt"
            />
          )}
        </>
      );
    case "access":
      return content.access.length ? (
        <Rows
          rows={content.access.map((row) => ({
            ...row,
            icon: <Icon icon={Link2} />,
            mark: <Icon icon={ChevronRight} />,
          }))}
        />
      ) : (
        <p>No links reported</p>
      );
    case "pinned":
      return (
        <>
          <p>Nothing pinned yet</p>
          {content.isLead && <p>Owners and admins pin files here</p>}
        </>
      );
    case "accepted-lately":
      return content.accepted ? (
        <AcceptedLately items={content.accepted} size="S" preview />
      ) : null;
    case "by-goal":
      return content.byGoal ? (
        <ByGoal goals={content.byGoal} size="S" preview />
      ) : null;
    case "since-you-looked":
      return content.since ? (
        <SinceYouLookedWidget changes={content.since} size="S" preview />
      ) : null;
    case "drafts":
      return content.drafts ? (
        <Drafts drafts={content.drafts} size="S" preview />
      ) : null;
    case "recent-files":
      return content.recent ? (
        <RecentFiles files={content.recent} size="S" preview />
      ) : null;
    case "kinds":
      return content.kinds ? (
        <Kinds kinds={content.kinds} size="S" preview />
      ) : null;
    case "largest":
      return content.largest ? (
        <LargestFiles files={content.largest} size="S" preview />
      ) : null;
    // The page draws its own Storage; this case is the layout gallery's preview.
    case "storage": {
      if (!content.storage) return null;
      const { usage, breakdowns } = content.storage;
      const breakdown = breakdowns?.find(
        ({ spaceIds }) => spaceIds.length === 1 && spaceIds[0] === spaceId,
      );
      return (
        <HomeStorage
          {...shownStorage(usage, breakdown)}
          size="S"
          phone={false}
          preview
        />
      );
    }
    default:
      return null;
  }
}
