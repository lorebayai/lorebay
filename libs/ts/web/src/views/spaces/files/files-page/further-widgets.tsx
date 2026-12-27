"use client";

import { useLocale, useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { ActorMark, type ActorIdentity } from "@lorebay/ui/actor-mark";
import { AgentMark, type AgentMarkProps } from "@lorebay/ui/agent-mark";
import {
  BarList,
  type BarListRow,
  type BarListSegment,
} from "@lorebay/ui/bar-list";
import {
  CheckPipsTrack,
  checkPipWords,
  type CheckPipState,
} from "@lorebay/ui/check-pips";
import { FileShelf } from "@lorebay/ui/file-shelf";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { StackedBar, type StackedBarPart } from "@lorebay/ui/stacked-bar";
import { useFormats } from "@lorebay/ui/format";
import { formatStorage } from "@lorebay/ui/storage-bar";
import { Tag } from "@lorebay/ui/tag";
import { Tile } from "@lorebay/ui/tile";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSize,
} from "@lorebay/ui/widget-frame";
import {
  BadgeCheck,
  ChartColumnIncreasing,
  Check,
  Clock,
  FilePenLine,
  History,
  Layers,
  Target,
} from "lucide-react";
import { useState } from "react";
import css from "./further-widgets.module.css";

const gigabyte = 1_000_000_000;
const draftOrderOptions = [
  { value: "recent", key: "web.files.furtherWidgets.draftOrderRecent" },
  { value: "by-goal", key: "web.files.furtherWidgets.draftOrderGoal" },
  { value: "by-agent", key: "web.files.furtherWidgets.draftOrderAgent" },
] as const;
const largestOrderOptions = [
  { value: "largest", key: "web.files.furtherWidgets.largestOrderLargest" },
  {
    value: "most-versions",
    key: "web.files.furtherWidgets.largestOrderVersions",
  },
  { value: "oldest", key: "web.files.furtherWidgets.largestOrderOldest" },
] as const;
const acceptedOrderOptions = [
  { value: "recent", key: "web.files.furtherWidgets.acceptedOrderRecent" },
  { value: "by-goal", key: "web.files.furtherWidgets.acceptedOrderGoal" },
  { value: "by-agent", key: "web.files.furtherWidgets.acceptedOrderAgent" },
] as const;
const goalOrderOptions = [
  { value: "review", key: "web.files.furtherWidgets.goalOrderReview" },
  { value: "worst-health", key: "web.files.furtherWidgets.goalOrderHealth" },
  { value: "recent", key: "web.files.furtherWidgets.goalOrderRecent" },
] as const;
const sinceOrderOptions = [
  { value: "most-change", key: "web.files.furtherWidgets.sinceOrderChange" },
  { value: "by-kind", key: "web.files.furtherWidgets.sinceOrderKind" },
] as const;
const recentOrderOptions = [
  { value: "recent", key: "web.files.furtherWidgets.recentOrderRecent" },
  { value: "for-you", key: "web.files.furtherWidgets.recentOrderForYou" },
] as const;
const kindOrderOptions = [
  { value: "largest", key: "web.files.furtherWidgets.kindOrderLargest" },
  { value: "az", key: "web.files.furtherWidgets.kindOrderAz" },
] as const;
function translatedOptions(
  options: readonly { value: string; key: Parameters<Translate>[0] }[],
  t: Translate,
) {
  return options.map(({ value, key }) => ({ value, label: t(key) }));
}
const furtherOrderConfigs = {
  drafts: { options: draftOrderOptions, defaultValue: "recent" },
  largest: { options: largestOrderOptions, defaultValue: "largest" },
  "accepted-lately": { options: acceptedOrderOptions, defaultValue: "recent" },
  "by-goal": { options: goalOrderOptions, defaultValue: "review" },
  "since-you-looked": {
    options: sinceOrderOptions,
    defaultValue: "most-change",
  },
  "recent-files": { options: recentOrderOptions, defaultValue: "recent" },
  kinds: { options: kindOrderOptions, defaultValue: "largest" },
} as const;

export function furtherWidgetOrderConfig(kind: string, t: Translate) {
  if (!Object.hasOwn(furtherOrderConfigs, kind)) return undefined;
  const config =
    furtherOrderConfigs[kind as keyof typeof furtherOrderConfigs];
  return {
    defaultValue: config.defaultValue,
    options: translatedOptions(config.options, t),
  };
}
const draftLimit = { S: 3, M: 5, L: 8, phone: 5 } as const;
const largestLimit = { S: 3, M: 5, L: 8, phone: 5 } as const;
const acceptedLimit = { S: 3, M: 5, L: 8, phone: 4 } as const;
const goalLimit = { S: 3, M: 5, L: 8, phone: 5 } as const;
const sinceLimit = { S: 1, M: 5, L: 8, phone: 1 } as const;
const recentLimit = { S: 3, M: 5, L: 8, phone: 5 } as const;
const kindLimit = { S: 3, M: 5, L: Infinity, phone: 2 } as const;
const healthRank: Readonly<Record<string, number>> = {
  "Off track": 0,
  "Blocked goal": 1,
  "At risk": 2,
  "Update missing": 3,
  "On track": 4,
  Proposed: 5,
};
const sinceKinds = [
  {
    id: "newFiles",
    labelKey: "web.files.furtherWidgets.newFiles",
    legendKey: "web.files.furtherWidgets.newFilesLegend",
    headingKey: "web.files.furtherWidgets.newFilesHeading",
    tone: "info",
  },
  {
    id: "newVersions",
    labelKey: "web.files.furtherWidgets.newVersions",
    legendKey: "web.files.furtherWidgets.newVersionsLegend",
    headingKey: "web.files.furtherWidgets.newVersionsHeading",
    tone: "warning",
  },
  {
    id: "verdicts",
    labelKey: "web.files.furtherWidgets.verdicts",
    legendKey: "web.files.furtherWidgets.verdictsLegend",
    headingKey: "web.files.furtherWidgets.verdictsHeading",
    tone: "success",
  },
] as const;
const healthOf = (health: string | undefined) =>
  health === undefined ? 4 : (healthRank[health] ?? 4);
const total = (row: GoalRow) =>
  row.toReview + row.returned + row.accepted + row.delivered;
const sinceTotal = (row: SinceGoal) =>
  row.newFiles + row.newVersions + row.verdicts;
const unfiledLast = (a: { unfiled?: boolean }, b: { unfiled?: boolean }) =>
  Number(Boolean(a.unfiled)) - Number(Boolean(b.unfiled));

export type DraftsOrder = (typeof draftOrderOptions)[number]["value"];
export type DraftAgent = Pick<
  AgentMarkProps,
  "name" | "letter" | "harness" | "tone"
>;

export type FileDraft = {
  id: string;
  title: string;
  preview: FileThumbnailPreview;
  version: number;
  minutes: number;
  age: string;
  agent: DraftAgent;
  goal: string;
  chapter?: string;
  onOpen?: () => void;
};

export type DraftsProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  drafts: readonly FileDraft[];
  order?: DraftsOrder;
  defaultOrder?: DraftsOrder;
  onOrderChange?: (order: DraftsOrder) => void;
  hideMenu?: boolean;
  preview?: boolean;
};

function emptyState(
  state: WidgetFrameProps["state"],
  message: string,
  shape: "bars" | "rows" = "rows",
): WidgetFrameProps["state"] {
  if (state?.kind === "empty") return { ...state, message };
  if (state?.kind === "loading") return { shape, ...state };
  return state;
}

export function Drafts({
  drafts,
  order,
  defaultOrder = "recent",
  onOrderChange,
  hideMenu,
  preview = false,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: DraftsProps) {
  const t = useTranslations();
  const format = useFormats();
  const draftOrders = translatedOptions(draftOrderOptions, t);
  const [localOrder, setLocalOrder] = useState<DraftsOrder>(defaultOrder);
  const boardOrder = draftOrderOptions.find(
    ({ value }) => value === menu?.order?.value,
  );
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const frameSize: WidgetFrameSize = preview ? "S" : size;
  const sorted = drafts.toSorted((a, b) => {
    if (activeOrder === "by-goal") {
      const rank = (goal: string) => (goal === "Unfiled" ? 1 : 0);
      return (
        rank(a.goal) - rank(b.goal) ||
        format.compare(a.goal, b.goal) ||
        a.minutes - b.minutes
      );
    }
    if (activeOrder === "by-agent")
      return (
        format.compare(a.agent.name, b.agent.name) || a.minutes - b.minutes
      );
    return a.minutes - b.minutes;
  });
  const emptyMessage = t("web.files.furtherWidgets.draftsEmpty");
  const frameState =
    state?.kind === "empty"
      ? emptyState(state, emptyMessage)
      : state?.kind === "loading"
        ? { ...state, kind: "loading" as const, shape: "rows" as const }
        : drafts.length === 0 && (!state || state.kind === "ready")
          ? { kind: "empty" as const, message: emptyMessage }
          : state;
  const showRows =
    drafts.length > 0 &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");
  const shown = sorted.slice(0, draftLimit[frameSize]);
  const shelf = showRows ? (
    <FileShelf
      title={t("web.files.furtherWidgets.draftsTitle")}
      items={shown.map((draft) => ({
        id: draft.id,
        title: draft.title,
        preview: draft.preview,
        draft: true,
        author: <AgentMark {...draft.agent} nested />,
        note: `v${String(draft.version)} · ${draft.age}${
          frameSize === "L" && draft.chapter ? ` · ${draft.chapter}` : ""
        }`,
        onOpen: draft.onOpen,
      }))}
    />
  ) : null;
  if (preview) return shelf ?? <p>{emptyMessage}</p>;
  return (
    <WidgetFrame
      {...frameProps}
      className={className}
      cardClassName={cardClassName}
      title={t("web.files.furtherWidgets.draftsTitle")}
      icon={FilePenLine}
      size={frameSize}
      state={frameState}
      menu={
        hideMenu
          ? undefined
          : {
              ...menu,
              order: {
                value: activeOrder,
                options: draftOrders,
                onChange(value) {
                  const next = draftOrderOptions.find(
                    (option) => option.value === value,
                  )?.value;
                  if (!next) return;
                  setLocalOrder(next);
                  onOrderChange?.(next);
                  menu?.order?.onChange(next);
                },
              },
            }
      }
    >
      {shelf}
    </WidgetFrame>
  );
}

export type LargestKept = {
  kind: "check" | "result";
  label: string;
};

export type LargestFile = {
  id: string;
  title: string;
  preview: FileThumbnailPreview;
  bytes: number;
  versionCount: number;
  kept: readonly LargestKept[];
  reclaimableBytes: number;
  ageDays: number;
  onOpen?: () => void;
};

export type LargestFilesOrder = (typeof largestOrderOptions)[number]["value"];

export type LargestFilesProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  files: readonly LargestFile[];
  order?: LargestFilesOrder;
  defaultOrder?: LargestFilesOrder;
  onOrderChange?: (order: LargestFilesOrder) => void;
  hideMenu?: boolean;
  preview?: boolean;
};

export function LargestFiles({
  files,
  order,
  defaultOrder = "largest",
  onOrderChange,
  hideMenu,
  preview = false,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: LargestFilesProps) {
  const t = useTranslations();
  const locale = useLocale();
  const largestOrders = translatedOptions(largestOrderOptions, t);
  const [localOrder, setLocalOrder] = useState<LargestFilesOrder>(defaultOrder);
  const boardOrder = largestOrderOptions.find(
    ({ value }) => value === menu?.order?.value,
  );
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const frameSize: WidgetFrameSize = preview ? "S" : size;
  const sorted = files.toSorted((a, b) => {
    if (activeOrder === "most-versions")
      return b.versionCount - a.versionCount || b.bytes - a.bytes;
    if (activeOrder === "oldest")
      return b.ageDays - a.ageDays || b.bytes - a.bytes;
    return b.bytes - a.bytes;
  });
  const maxBytes = Math.max(1, ...files.map(({ bytes }) => bytes));
  const reclaimable = formatStorage(
    locale,
    files.reduce((total, file) => total + file.reclaimableBytes, 0) / gigabyte,
  );
  const emptyMessage = t("web.files.furtherWidgets.largestEmpty");
  const frameState =
    state?.kind === "empty"
      ? emptyState(state, emptyMessage)
      : state?.kind === "loading"
        ? { ...state, kind: "loading" as const, shape: "rows" as const }
        : files.length === 0 && (!state || state.kind === "ready")
          ? { kind: "empty" as const, message: emptyMessage }
          : state;
  const showRows =
    files.length > 0 &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");
  const shown = sorted.slice(0, largestLimit[frameSize]);
  const rows = showRows ? (
    <>
      <ul
        className={css.largestList}
        aria-label={t("web.files.furtherWidgets.largestTitle")}
      >
        {shown.map((file) => (
          <li key={file.id} className={css.largestRow}>
            {file.onOpen && (
              <button
                type="button"
                className={css.largestOpen}
                aria-label={file.title}
                onClick={file.onOpen}
              />
            )}
            <span className={css.largestThumb}>
              <FileThumbnail preview={file.preview} size="xs" />
            </span>
            <span className={css.largestCopy}>
              <span className={css.largestHead}>
                <strong className={css.largestTitle}>{file.title}</strong>
                <span className={css.largestSize}>
                  {formatStorage(locale, file.bytes / gigabyte)}
                </span>
              </span>
              <span className={css.largestBar} aria-hidden="true">
                <span
                  style={{
                    inlineSize: `${String(
                      Math.max(4, Math.round((file.bytes / maxBytes) * 100)),
                    )}%`,
                  }}
                />
              </span>
              <span className={css.largestMeta}>
                <span className={css.largestVersions}>
                  {t("web.files.furtherWidgets.versionCount", {
                    count: file.versionCount,
                  })}
                </span>
                {file.kept.map((chip, index) => (
                  <Tag
                    key={`${chip.kind}-${String(index)}`}
                    icon={Check}
                    truncate={false}
                  >
                    {chip.label}
                  </Tag>
                ))}
              </span>
            </span>
          </li>
        ))}
      </ul>
      {shown.length > 0 && (
        <p className={css.reclaimable}>
          {t("web.files.furtherWidgets.reclaimable", { amount: reclaimable })}
        </p>
      )}
    </>
  ) : null;
  if (preview) return rows ?? <p>{emptyMessage}</p>;
  return (
    <WidgetFrame
      {...frameProps}
      className={className}
      cardClassName={cardClassName}
      title={t("web.files.furtherWidgets.largestTitle")}
      icon={ChartColumnIncreasing}
      size={frameSize}
      state={frameState}
      menu={
        hideMenu
          ? undefined
          : {
              ...menu,
              order: {
                value: activeOrder,
                options: largestOrders,
                onChange(value) {
                  const next = largestOrderOptions.find(
                    (option) => option.value === value,
                  )?.value;
                  if (!next) return;
                  setLocalOrder(next);
                  onOrderChange?.(next);
                  menu?.order?.onChange(next);
                },
              },
            }
      }
    >
      {rows}
    </WidgetFrame>
  );
}

export type AcceptedFile = {
  id: string;
  title: string;
  preview: FileThumbnailPreview;
  age?: string;
  version?: string;
};

export type AcceptedResult = {
  id: string;
  name: string;
  files: readonly AcceptedFile[];
  agent: string;
  accepter: ActorIdentity;
  goal: string;
  acceptedDays: number;
  age?: string;
  onOpen?: () => void;
};

function acceptedFacts(t: Translate, result: AcceptedResult) {
  const count = t("web.files.furtherWidgets.fileCount", {
    count: result.files.length,
  });
  return result.age ? `${count} · ${result.age}` : count;
}

export type AcceptedLatelyOrder =
  (typeof acceptedOrderOptions)[number]["value"];

export type AcceptedLatelyProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  items: readonly AcceptedResult[];
  order?: AcceptedLatelyOrder;
  defaultOrder?: AcceptedLatelyOrder;
  onOrderChange?: (order: AcceptedLatelyOrder) => void;
  hideMenu?: boolean;
  preview?: boolean;
};

export function AcceptedLately({
  items,
  order,
  defaultOrder = "recent",
  onOrderChange,
  hideMenu,
  preview = false,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: AcceptedLatelyProps) {
  const t = useTranslations();
  const format = useFormats();
  const acceptedOrders = translatedOptions(acceptedOrderOptions, t);
  const [localOrder, setLocalOrder] =
    useState<AcceptedLatelyOrder>(defaultOrder);
  const boardOrder = acceptedOrderOptions.find(
    ({ value }) => value === menu?.order?.value,
  );
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const frameSize: WidgetFrameSize = preview ? "S" : size;
  const sorted = items.toSorted((a, b) => {
    if (activeOrder === "by-goal")
      return (
        unfiledLast(
          { unfiled: a.goal === "Unfiled" },
          { unfiled: b.goal === "Unfiled" },
        ) ||
        format.compare(a.goal, b.goal) ||
        a.acceptedDays - b.acceptedDays ||
        format.compare(a.name, b.name)
      );
    if (activeOrder === "by-agent")
      return (
        format.compare(a.agent, b.agent) ||
        a.acceptedDays - b.acceptedDays ||
        format.compare(a.name, b.name)
      );
    return a.acceptedDays - b.acceptedDays || format.compare(a.name, b.name);
  });
  const emptyMessage = t("web.files.furtherWidgets.acceptedEmpty");
  const frameState =
    state?.kind === "empty"
      ? emptyState(state, emptyMessage)
      : state?.kind === "loading"
        ? { ...state, kind: "loading" as const, shape: "rows" as const }
        : items.length === 0 && (!state || state.kind === "ready")
          ? { kind: "empty" as const, message: emptyMessage }
          : state;
  const showRows =
    items.length > 0 &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");
  const shown = sorted.slice(0, acceptedLimit[frameSize]);
  const body = showRows ? (
    <div className={css.acceptedFrame} data-size={frameSize}>
      <FileShelf
        title={t("web.files.furtherWidgets.acceptedTitle")}
        items={shown.flatMap((result) => {
          const [top, ...rest] = result.files;
          if (!top) return [];
          return [
            {
              id: result.id,
              title: result.name,
              preview: top.preview,
              stack: rest.length
                ? {
                    behind: rest.slice(0, 2).map((file) => file.preview),
                    more: rest.length,
                  }
                : undefined,
              author: (
                <span className={css.acceptedMeta}>
                  <span className={css.acceptedFacts}>
                    {acceptedFacts(t, result)}
                  </span>
                  <span className={css.acceptedBy}>
                    {t.rich("web.files.furtherWidgets.acceptedByActor", {
                      actor: () => <ActorMark actor={result.accepter} />,
                    })}
                  </span>
                </span>
              ),
              onOpen: result.onOpen,
            },
          ];
        })}
      />
    </div>
  ) : null;
  if (preview) return body ?? <p>{emptyMessage}</p>;
  return (
    <WidgetFrame
      {...frameProps}
      className={className}
      cardClassName={cardClassName}
      title={t("web.files.furtherWidgets.acceptedTitle")}
      icon={BadgeCheck}
      size={frameSize}
      state={frameState}
      menu={
        hideMenu
          ? undefined
          : {
              ...menu,
              order: {
                value: activeOrder,
                options: acceptedOrders,
                onChange(value) {
                  const next = acceptedOrderOptions.find(
                    (option) => option.value === value,
                  )?.value;
                  if (!next) return;
                  setLocalOrder(next);
                  onOrderChange?.(next);
                  menu?.order?.onChange(next);
                },
              },
            }
      }
    >
      {body}
    </WidgetFrame>
  );
}

export type GoalNewest = {
  title: string;
  preview: FileThumbnailPreview;
};

export type GoalCheck = {
  key: string;
  text: string;
  state: CheckPipState;
};

export type GoalRow = {
  id: string;
  name: string;
  unfiled?: boolean;
  toReview: number;
  returned: number;
  accepted: number;
  delivered: number;
  newest?: GoalNewest;
  health?: string;
  checks?: readonly GoalCheck[];
  recentDays: number;
};

export type ByGoalOrder = (typeof goalOrderOptions)[number]["value"];

export type ByGoalProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  goals: readonly GoalRow[];
  order?: ByGoalOrder;
  defaultOrder?: ByGoalOrder;
  onOrderChange?: (order: ByGoalOrder) => void;
  hideMenu?: boolean;
  preview?: boolean;
};

export function ByGoal({
  goals,
  order,
  defaultOrder = "review",
  onOrderChange,
  hideMenu,
  preview = false,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: ByGoalProps) {
  const t = useTranslations();
  const format = useFormats();
  const goalOrders = translatedOptions(goalOrderOptions, t);
  const [localOrder, setLocalOrder] = useState<ByGoalOrder>(defaultOrder);
  const boardOrder = goalOrderOptions.find(
    ({ value }) => value === menu?.order?.value,
  );
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const frameSize: WidgetFrameSize = preview ? "S" : size;
  const sorted = goals.toSorted((a, b) => {
    const last = unfiledLast(a, b);
    if (last) return last;
    if (activeOrder === "worst-health")
      return (
        healthOf(a.health) - healthOf(b.health) ||
        b.toReview - a.toReview ||
        format.compare(a.name, b.name)
      );
    if (activeOrder === "recent")
      return (
        a.recentDays - b.recentDays ||
        b.toReview - a.toReview ||
        format.compare(a.name, b.name)
      );
    return (
      b.toReview - a.toReview ||
      b.returned - a.returned ||
      total(b) - total(a) ||
      format.compare(a.name, b.name)
    );
  });
  const emptyMessage = t("web.files.furtherWidgets.byGoalEmpty");
  const frameState =
    state?.kind === "empty"
      ? emptyState(state, emptyMessage, "bars")
      : state?.kind === "loading"
        ? { ...state, kind: "loading" as const, shape: "bars" as const }
        : goals.length === 0 && (!state || state.kind === "ready")
          ? { kind: "empty" as const, message: emptyMessage }
          : state;
  const showRows =
    goals.length > 0 &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");
  const shown = sorted.slice(0, goalLimit[frameSize]);
  const segmentsFor = (row: GoalRow): BarListSegment[] =>
    [
      {
        id: "to-review",
        label: t("web.files.furtherWidgets.segmentToReview"),
        value: row.toReview,
      },
      {
        id: "returned",
        label: t("web.files.furtherWidgets.segmentReturned"),
        value: row.returned,
      },
      {
        id: "accepted",
        label: t("web.files.furtherWidgets.segmentAccepted"),
        value: row.accepted,
      },
      {
        id: "delivered",
        label: t("web.files.furtherWidgets.segmentDelivered"),
        value: row.delivered,
      },
    ].filter((segment) => segment.value > 0);
  const detailFor = (row: GoalRow): NonNullable<BarListRow["detail"]> => {
    const showThumb =
      frameSize === "M" || frameSize === "L" || frameSize === "phone";
    const showPips = frameSize === "L" && Boolean(row.checks?.length);
    const checks = row.checks ?? [];
    return {
      content: (
        <span className={css.goalDetail}>
          <Tile
            icon={Target}
            size="xs"
            tone={row.unfiled ? "tint-3" : "tint-1"}
          />
          {showThumb && row.newest && (
            <span className={css.goalThumb}>
              <FileThumbnail preview={row.newest.preview} size="xs" />
            </span>
          )}
          {showPips && (
            <CheckPipsTrack
              className={css.goalPips}
              variant="pips"
              name={t("web.files.furtherWidgets.goalChecks", {
                name: `\u2068${row.name}\u2069`,
              })}
              items={checks.map((check) => ({
                key: check.key,
                label: `${check.key} ${check.text}: ${checkPipWords(t, check)}`,
                state: check.state,
              }))}
            />
          )}
        </span>
      ),
      text: showThumb && row.newest ? row.newest.title : "",
    };
  };
  const barRows: BarListRow[] = shown.map((row) => ({
    id: row.id,
    label: row.name,
    detail: detailFor(row),
    segments: segmentsFor(row),
  }));
  const body = showRows ? (
    <div className={css.goalFrame}>
      <BarList
        name={t("web.files.furtherWidgets.requestedFilesByGoal")}
        rows={barRows}
        rowsClassName={css.goalRows}
      />
    </div>
  ) : null;
  if (preview) return body ?? <p>{emptyMessage}</p>;
  return (
    <WidgetFrame
      {...frameProps}
      className={className}
      cardClassName={cardClassName}
      title={t("web.files.furtherWidgets.byGoalTitle")}
      icon={Target}
      size={frameSize}
      state={frameState}
      menu={
        hideMenu
          ? undefined
          : {
              ...menu,
              order: {
                value: activeOrder,
                options: goalOrders,
                onChange(value) {
                  const next = goalOrderOptions.find(
                    (option) => option.value === value,
                  )?.value;
                  if (!next) return;
                  setLocalOrder(next);
                  onOrderChange?.(next);
                  menu?.order?.onChange(next);
                },
              },
            }
      }
    >
      {body}
    </WidgetFrame>
  );
}

export type SinceGoal = {
  id: string;
  name: string;
  newFiles: number;
  newVersions: number;
  verdicts: number;
};

export type SinceNewest = {
  id: string;
  title: string;
  preview: FileThumbnailPreview;
};

export type SinceLooked = {
  goals: readonly SinceGoal[];
  newest: readonly SinceNewest[];
};

export type SinceYouLookedOrder = (typeof sinceOrderOptions)[number]["value"];

export type SinceYouLookedWidgetProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  changes: SinceLooked;
  order?: SinceYouLookedOrder;
  defaultOrder?: SinceYouLookedOrder;
  onOrderChange?: (order: SinceYouLookedOrder) => void;
  hideMenu?: boolean;
  preview?: boolean;
};

function sincePartLabel(
  t: Translate,
  kind: (typeof sinceKinds)[number],
  count: number,
): string {
  return t(kind.labelKey, { count });
}

function sinceParts(t: Translate, row: SinceGoal): StackedBarPart[] {
  return sinceKinds.map((kind) => {
    const count = row[kind.id];
    return {
      id: kind.id,
      label: sincePartLabel(t, kind, count),
      count,
      tone: kind.tone,
    };
  });
}

export function SinceYouLookedWidget({
  changes,
  order,
  defaultOrder = "most-change",
  onOrderChange,
  hideMenu,
  preview = false,
  size = "S",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: SinceYouLookedWidgetProps) {
  const t = useTranslations();
  const format = useFormats();
  const sinceOrders = translatedOptions(sinceOrderOptions, t);
  const [localOrder, setLocalOrder] =
    useState<SinceYouLookedOrder>(defaultOrder);
  const boardOrder = sinceOrderOptions.find(
    ({ value }) => value === menu?.order?.value,
  );
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const frameSize: WidgetFrameSize = preview ? "S" : size;
  const goals = changes.goals.filter((goal) => sinceTotal(goal) > 0);
  const emptyMessage = t("web.files.furtherWidgets.sinceEmpty");
  const frameState =
    state?.kind === "empty"
      ? emptyState(state, emptyMessage, "bars")
      : state?.kind === "loading"
        ? { ...state, kind: "loading" as const, shape: "bars" as const }
        : goals.length === 0 && (!state || state.kind === "ready")
          ? { kind: "empty" as const, message: emptyMessage }
          : state;
  const showRows =
    goals.length > 0 &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");
  const sorted = goals.toSorted(
    (a, b) => sinceTotal(b) - sinceTotal(a) || format.compare(a.name, b.name),
  );
  const aggregate = sinceParts(
    t,
    sinceKinds.reduce<SinceGoal>(
      (totals, kind) => ({
        ...totals,
        [kind.id]: goals.reduce((sum, goal) => sum + goal[kind.id], 0),
      }),
      {
        id: "all",
        name: t("web.files.furtherWidgets.allChanges"),
        newFiles: 0,
        newVersions: 0,
        verdicts: 0,
      },
    ),
  );
  const legend = (
    <ul
      className={css.sinceLegend}
      aria-label={t("web.files.furtherWidgets.changesByKind")}
    >
      {sinceKinds.map((kind) => {
        const count = goals.reduce((sum, goal) => sum + goal[kind.id], 0);
        if (!count) return null;
        return (
          <li key={kind.id}>
            <i data-tone={kind.tone} aria-hidden="true" />
            {t.rich(kind.legendKey, {
              count,
              b: (chunks) => <b>{chunks}</b>,
            })}
          </li>
        );
      })}
    </ul>
  );
  const goalRows = sorted.slice(0, sinceLimit[frameSize]).map((goal) => (
    <li key={goal.id} className={css.sinceRow}>
      <span className={css.sinceGoal}>{goal.name}</span>
      <StackedBar
        name={t("web.files.furtherWidgets.goalChanges", {
          name: `\u2068${goal.name}\u2069`,
        })}
        variant="state"
        legend={false}
        parts={sinceParts(t, goal)}
      />
    </li>
  ));
  const kindRows: BarListRow[] = sinceKinds
    .map((kind) => ({
      id: kind.id,
      label: t(kind.headingKey),
      segments: sorted
        .filter((goal) => goal[kind.id] > 0)
        .map((goal) => ({
          id: goal.id,
          label: goal.name,
          value: goal[kind.id],
        })),
    }))
    .filter((row) => row.segments.length > 0);
  const newest =
    frameSize === "L" && changes.newest.length > 0 ? (
      <ul
        className={css.sinceNewest}
        aria-label={t("web.files.furtherWidgets.newestFiles")}
      >
        {changes.newest.slice(0, 3).map((file) => (
          <li key={file.id}>
            <span className={css.sinceHalo}>
              <FileThumbnail
                preview={file.preview}
                size="xs"
                aria-label={file.title}
              />
            </span>
          </li>
        ))}
      </ul>
    ) : null;
  const body = showRows ? (
    <div className={css.sinceLayout} data-size={frameSize}>
      {frameSize === "S" || frameSize === "phone" ? (
        <div className={css.sinceCompact}>
          <StackedBar
            name={t("web.files.furtherWidgets.sinceByKind")}
            variant="state"
            legend={false}
            parts={aggregate}
          />
          {legend}
        </div>
      ) : (
        <div className={css.sinceChart}>
          {activeOrder === "by-kind" ? (
            <BarList
              name={t("web.files.furtherWidgets.sinceByKind")}
              rows={kindRows}
            />
          ) : (
            <ul
              className={css.sinceRows}
              aria-label={t("web.files.furtherWidgets.sinceByGoal")}
            >
              {goalRows}
            </ul>
          )}
          {legend}
        </div>
      )}
      {newest}
    </div>
  ) : null;
  if (preview) return body ?? <p>{emptyMessage}</p>;
  return (
    <WidgetFrame
      {...frameProps}
      className={className}
      cardClassName={cardClassName}
      title={t("web.files.furtherWidgets.sinceTitle")}
      icon={History}
      size={frameSize}
      state={frameState}
      menu={
        hideMenu
          ? undefined
          : {
              ...menu,
              order: {
                value: activeOrder,
                options: sinceOrders,
                onChange(value) {
                  const next = sinceOrderOptions.find(
                    (option) => option.value === value,
                  )?.value;
                  if (!next) return;
                  setLocalOrder(next);
                  onOrderChange?.(next);
                  menu?.order?.onChange(next);
                },
              },
            }
      }
    >
      {body}
    </WidgetFrame>
  );
}

export type RecentFile = {
  id: string;
  title: string;
  preview: FileThumbnailPreview;
  note: string;
  madeForReader: boolean;
  minutes: number;
  onOpen?: () => void;
};

export type RecentFilesOrder = (typeof recentOrderOptions)[number]["value"];

export type RecentFilesProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  files: readonly RecentFile[];
  order?: RecentFilesOrder;
  defaultOrder?: RecentFilesOrder;
  onOrderChange?: (order: RecentFilesOrder) => void;
  hideMenu?: boolean;
  preview?: boolean;
};

export function RecentFiles({
  files,
  order,
  defaultOrder = "recent",
  onOrderChange,
  hideMenu,
  preview = false,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: RecentFilesProps) {
  const t = useTranslations();
  const format = useFormats();
  const recentOrders = translatedOptions(recentOrderOptions, t);
  const [localOrder, setLocalOrder] = useState<RecentFilesOrder>(defaultOrder);
  const boardOrder = recentOrderOptions.find(
    ({ value }) => value === menu?.order?.value,
  );
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const frameSize: WidgetFrameSize = preview ? "S" : size;
  const visible =
    activeOrder === "for-you"
      ? files.filter((file) => file.madeForReader)
      : files;
  const sorted = visible.toSorted(
    (a, b) => a.minutes - b.minutes || format.compare(a.title, b.title),
  );
  const emptyMessage = t("web.files.furtherWidgets.recentEmpty");
  const frameState =
    state?.kind === "empty"
      ? emptyState(state, emptyMessage)
      : state?.kind === "loading"
        ? { ...state, kind: "loading" as const, shape: "rows" as const }
        : visible.length === 0 && (!state || state.kind === "ready")
          ? { kind: "empty" as const, message: emptyMessage }
          : state;
  const showRows =
    visible.length > 0 &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");
  const shown = sorted.slice(0, recentLimit[frameSize]);
  const shelf = showRows ? (
    <FileShelf
      title={t("web.files.furtherWidgets.recentTitle")}
      items={shown.map((file) => ({
        id: file.id,
        title: file.title,
        preview: file.preview,
        note:
          activeOrder === "for-you" && file.madeForReader
            ? t("web.files.furtherWidgets.forYou")
            : file.note,
        onOpen: file.onOpen,
      }))}
    />
  ) : null;
  if (preview) return shelf ?? <p>{emptyMessage}</p>;
  return (
    <WidgetFrame
      {...frameProps}
      className={className}
      cardClassName={cardClassName}
      title={t("web.files.furtherWidgets.recentTitle")}
      icon={Clock}
      size={frameSize}
      state={frameState}
      menu={
        hideMenu
          ? undefined
          : {
              ...menu,
              order: {
                value: activeOrder,
                options: recentOrders,
                onChange(value) {
                  const next = recentOrderOptions.find(
                    (option) => option.value === value,
                  )?.value;
                  if (!next) return;
                  setLocalOrder(next);
                  onOrderChange?.(next);
                  menu?.order?.onChange(next);
                },
              },
            }
      }
    >
      {shelf}
    </WidgetFrame>
  );
}

export type KindSourceCount = {
  id: string;
  source: string;
  count: number;
  bytes: number;
};

export type KindCount = {
  id: string;
  label: string;
  count: number;
  bytes: number;
  sources?: readonly KindSourceCount[];
};

export type KindOrder = (typeof kindOrderOptions)[number]["value"];
export type KindMode = "count" | "size";

type KindDisplayRow = {
  id: string;
  label: string;
  sublabel?: string;
  count: number;
  bytes: number;
};

export type KindsProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  kinds: readonly KindCount[];
  order?: KindOrder;
  defaultOrder?: KindOrder;
  onOrderChange?: (order: KindOrder) => void;
  hideMenu?: boolean;
  preview?: boolean;
};

export function Kinds({
  kinds,
  order,
  defaultOrder = "largest",
  onOrderChange,
  hideMenu,
  preview = false,
  size = "S",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: KindsProps) {
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const kindOrders = translatedOptions(kindOrderOptions, t);
  const [localOrder, setLocalOrder] = useState<KindOrder>(defaultOrder);
  const [mode, setMode] = useState<KindMode>("count");
  const boardOrder = kindOrderOptions.find(
    ({ value }) => value === menu?.order?.value,
  );
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const frameSize: WidgetFrameSize = preview ? "S" : size;
  const baseRows = kinds.filter((row) => row.count > 0 || row.bytes > 0);
  const rows: KindDisplayRow[] =
    frameSize === "L"
      ? baseRows.flatMap((row) =>
          row.id === "links" && row.sources?.length
            ? row.sources.map((source) => ({
                id: `${row.id}:${source.id}`,
                label: row.label,
                sublabel: source.source,
                count: source.count,
                bytes: source.bytes,
              }))
            : [
                {
                  id: row.id,
                  label: row.label,
                  count: row.count,
                  bytes: row.bytes,
                },
              ],
        )
      : baseRows.map((row) => ({
          id: row.id,
          label: row.label,
          count: row.count,
          bytes: row.bytes,
        }));
  const metric = (row: KindDisplayRow) =>
    mode === "size" ? row.bytes : row.count;
  const sorted = rows.toSorted((a, b) => {
    if (activeOrder === "az")
      return (
        format.compare(a.label, b.label) ||
        format.compare(a.sublabel ?? "", b.sublabel ?? "") ||
        format.compare(a.id, b.id)
      );
    return metric(b) - metric(a) || format.compare(a.label, b.label);
  });
  const emptyMessage = t("web.files.furtherWidgets.kindsEmpty");
  const frameState =
    state?.kind === "empty"
      ? emptyState(state, emptyMessage, "bars")
      : state?.kind === "loading"
        ? { ...state, kind: "loading" as const, shape: "bars" as const }
        : baseRows.length === 0 && (!state || state.kind === "ready")
          ? { kind: "empty" as const, message: emptyMessage }
          : state;
  const showRows =
    baseRows.length > 0 &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");
  const limit = kindLimit[frameSize];
  const shown = limit === Infinity ? sorted : sorted.slice(0, limit);
  const more = frameSize === "phone" ? sorted.length - shown.length : 0;
  const unit: "count" | ((value: number) => string) =
    mode === "size"
      ? (value: number) => formatStorage(locale, value / gigabyte)
      : "count";
  const barRows: BarListRow[] = shown.map((row) => ({
    id: row.id,
    label: row.label,
    sublabel: row.sublabel,
    value: metric(row),
  }));
  const body = showRows ? (
    <div className={css.kindsBody}>
      {!preview && (
        <div className={css.kindsTools}>
          <SegmentedControl
            aria-label={t("web.files.furtherWidgets.countOrSize")}
            size={frameSize === "phone" ? "touch" : undefined}
            value={mode}
            onValueChange={(value) => {
              if (value === "count" || value === "size") setMode(value);
            }}
          >
            <SegmentedControlItem value="count">
              {t("web.files.furtherWidgets.count")}
            </SegmentedControlItem>
            <SegmentedControlItem value="size">
              {t("web.files.furtherWidgets.size")}
            </SegmentedControlItem>
          </SegmentedControl>
        </div>
      )}
      <BarList
        name={
          mode === "size"
            ? t("web.files.furtherWidgets.kindsBySize")
            : t("web.files.furtherWidgets.kindsByCount")
        }
        unit={unit}
        rows={barRows}
        rowsClassName={css.kindRows}
      />
      {more > 0 && <p className={css.kindsMore}>+ {format.number(more)}</p>}
    </div>
  ) : null;
  if (preview) return body ?? <p>{emptyMessage}</p>;
  return (
    <WidgetFrame
      {...frameProps}
      className={className}
      cardClassName={cardClassName}
      title={t("web.files.furtherWidgets.kindsTitle")}
      icon={Layers}
      size={frameSize}
      state={frameState}
      menu={
        hideMenu
          ? undefined
          : {
              ...menu,
              order: {
                value: activeOrder,
                options: kindOrders,
                onChange(value) {
                  const next = kindOrderOptions.find(
                    (option) => option.value === value,
                  )?.value;
                  if (!next) return;
                  setLocalOrder(next);
                  onOrderChange?.(next);
                  menu?.order?.onChange(next);
                },
              },
            }
      }
    >
      {body}
    </WidgetFrame>
  );
}
