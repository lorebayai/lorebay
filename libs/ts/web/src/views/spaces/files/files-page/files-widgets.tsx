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
  Drafts,
  LargestFiles,
  type FileDraft,
  type LargestFile,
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
  drafts?: readonly FileDraft[];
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
    id: "drafts",
    title: "Drafts",
    group: "Agents",
    description: "The latest drafts in working tasks.",
    size: "M",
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
    case "drafts":
      return content.drafts ? (
        <Drafts drafts={content.drafts} size="S" preview />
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
