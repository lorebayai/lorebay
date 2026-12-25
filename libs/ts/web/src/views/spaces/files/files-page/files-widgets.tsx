"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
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

const galleryGroups = {
  Outcomes: {
    title: "web.files.filesWidgets.groupOutcomes",
    question: "web.files.filesWidgets.groupOutcomesQuestion",
  },
  "Catch-up": {
    title: "web.files.filesWidgets.groupCatchUp",
    question: "web.files.filesWidgets.groupCatchUpQuestion",
  },
  Agents: {
    title: "web.files.filesWidgets.groupAgents",
    question: "web.files.filesWidgets.groupAgentsQuestion",
  },
  Shortcuts: {
    title: "web.files.filesWidgets.groupShortcuts",
    question: "web.files.filesWidgets.groupShortcutsQuestion",
  },
  Upkeep: {
    title: "web.files.filesWidgets.groupUpkeep",
    question: "web.files.filesWidgets.groupUpkeepQuestion",
  },
} as const;

export type FurtherFileWidget = {
  id: string;
  group: keyof typeof galleryGroups;
  titleKey:
    | "web.files.filesWidgets.acceptedTitle"
    | "web.files.filesWidgets.byGoalTitle"
    | "web.files.filesWidgets.sinceTitle"
    | "web.files.filesWidgets.draftsTitle"
    | "web.files.filesWidgets.recentTitle"
    | "web.files.filesWidgets.kindsTitle"
    | "web.files.filesWidgets.largestTitle";
  descriptionKey:
    | "web.files.filesWidgets.acceptedDescription"
    | "web.files.filesWidgets.byGoalDescription"
    | "web.files.filesWidgets.sinceDescription"
    | "web.files.filesWidgets.draftsDescription"
    | "web.files.filesWidgets.recentDescription"
    | "web.files.filesWidgets.kindsDescription"
    | "web.files.filesWidgets.largestDescription";
  size: WidgetFrameDesktopSize;
  gate?: "seen_state" | "recent_files";
};

export const furtherFileWidgets: readonly FurtherFileWidget[] = [
  {
    id: "accepted-lately",
    group: "Outcomes",
    titleKey: "web.files.filesWidgets.acceptedTitle",
    descriptionKey: "web.files.filesWidgets.acceptedDescription",
    size: "M",
  },
  {
    id: "by-goal",
    group: "Outcomes",
    titleKey: "web.files.filesWidgets.byGoalTitle",
    descriptionKey: "web.files.filesWidgets.byGoalDescription",
    size: "M",
  },
  {
    id: "since-you-looked",
    group: "Catch-up",
    titleKey: "web.files.filesWidgets.sinceTitle",
    descriptionKey: "web.files.filesWidgets.sinceDescription",
    size: "S",
    gate: "seen_state",
  },
  {
    id: "drafts",
    group: "Agents",
    titleKey: "web.files.filesWidgets.draftsTitle",
    descriptionKey: "web.files.filesWidgets.draftsDescription",
    size: "M",
  },
  {
    id: "recent-files",
    group: "Shortcuts",
    titleKey: "web.files.filesWidgets.recentTitle",
    descriptionKey: "web.files.filesWidgets.recentDescription",
    size: "M",
    gate: "recent_files",
  },
  {
    id: "kinds",
    group: "Shortcuts",
    titleKey: "web.files.filesWidgets.kindsTitle",
    descriptionKey: "web.files.filesWidgets.kindsDescription",
    size: "S",
  },
  {
    id: "largest",
    group: "Upkeep",
    titleKey: "web.files.filesWidgets.largestTitle",
    descriptionKey: "web.files.filesWidgets.largestDescription",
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
  t: Translate,
): FileGalleryGroup[] {
  const groups = new Map<string, FileGalleryGroup["widgets"][number][]>();
  for (const entry of furtherFileWidgets) {
    if (entry.gate && !isReleased(entry.gate, released)) continue;
    const widgets = groups.get(entry.group) ?? [];
    groups.set(entry.group, [
      ...widgets,
      {
        id: entry.id,
        title: t(entry.titleKey),
        description: t(entry.descriptionKey),
        defaultSize: entry.size,
      },
    ]);
  }
  return [...groups].map(([group, widgets]) => {
    const labels = galleryGroups[group as keyof typeof galleryGroups];
    return {
      id: group,
      title: t(labels.title),
      question: t(labels.question),
      widgets,
    };
  });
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
  const t = useTranslations();
  switch (kind) {
    case "latest":
      return (
        <>
          <SampleRows
            variant="files"
            labels={{ filesNote: t("web.files.filesWidgets.latestEmpty") }}
          />
          {content.prompt && (
            <PromptCopyAction
              text={content.prompt}
              label={t("web.files.filesWidgets.copyPrompt")}
              size="page-action"
              variant="primary"
              fallbackLabel={t("web.files.filesWidgets.promptFallback")}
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
        <p>{t("web.files.filesWidgets.noLinksReported")}</p>
      );
    case "pinned":
      return (
        <>
          <p>{t("web.files.filesWidgets.nothingPinned")}</p>
          {content.isLead && <p>{t("web.files.filesWidgets.pinHint")}</p>}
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
