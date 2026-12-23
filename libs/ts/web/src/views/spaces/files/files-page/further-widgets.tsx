"use client";

import { useLocale, useTranslations } from "#translator";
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
const collator = new Intl.Collator("en-US");
const draftOrders = [
  { value: "recent", label: "Most recently written" },
  { value: "by-goal", label: "By goal" },
  { value: "by-agent", label: "By agent, A–Z" },
] as const;
const largestOrders = [
  { value: "largest", label: "Largest first" },
  { value: "most-versions", label: "Most versions" },
  { value: "oldest", label: "Oldest of the large files" },
] as const;
const acceptedOrders = [
  { value: "recent", label: "Most recently accepted" },
  { value: "by-goal", label: "By goal" },
  { value: "by-agent", label: "By agent, A–Z" },
] as const;
const goalOrders = [
  { value: "review", label: "Most to review first" },
  { value: "worst-health", label: "Worst health first" },
  { value: "recent", label: "Most recent delivery" },
] as const;
const sinceOrders = [
  { value: "most-change", label: "Goals with the most change" },
  { value: "by-kind", label: "By kind of change" },
] as const;
const recentOrders = [
  { value: "recent", label: "Most recent" },
  { value: "for-you", label: "Only those made for you" },
] as const;
const kindOrders = [
  { value: "largest", label: "Largest first" },
  { value: "az", label: "A–Z" },
] as const;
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
  { id: "newFiles", label: "new files", one: "new file", tone: "info" },
  {
    id: "newVersions",
    label: "new versions",
    one: "new version",
    tone: "warning",
  },
  { id: "verdicts", label: "verdicts", one: "verdict", tone: "success" },
] as const;
const healthOf = (health: string | undefined) =>
  health === undefined ? 4 : (healthRank[health] ?? 4);
const total = (row: GoalRow) =>
  row.toReview + row.returned + row.accepted + row.delivered;
const sinceTotal = (row: SinceGoal) =>
  row.newFiles + row.newVersions + row.verdicts;
const unfiledLast = (a: { unfiled?: boolean }, b: { unfiled?: boolean }) =>
  Number(Boolean(a.unfiled)) - Number(Boolean(b.unfiled));

export type DraftsOrder = (typeof draftOrders)[number]["value"];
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
  preview = false,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: DraftsProps) {
  const [localOrder, setLocalOrder] = useState<DraftsOrder>(defaultOrder);
  const boardOrder = draftOrders.find(
    ({ value }) => value === menu?.order?.value,
  );
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const frameSize: WidgetFrameSize = preview ? "S" : size;
  const sorted = drafts.toSorted((a, b) => {
    if (activeOrder === "by-goal") {
      const rank = (goal: string) => (goal === "Unfiled" ? 1 : 0);
      return (
        rank(a.goal) - rank(b.goal) ||
        collator.compare(a.goal, b.goal) ||
        a.minutes - b.minutes
      );
    }
    if (activeOrder === "by-agent")
      return (
        collator.compare(a.agent.name, b.agent.name) || a.minutes - b.minutes
      );
    return a.minutes - b.minutes;
  });
  const emptyMessage = "No drafts in progress";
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
      title="Drafts"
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
      title="Drafts"
      icon={FilePenLine}
      size={frameSize}
      state={frameState}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: draftOrders,
          onChange(value) {
            const next = draftOrders.find(
              (option) => option.value === value,
            )?.value;
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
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

export type LargestFilesOrder = (typeof largestOrders)[number]["value"];

export type LargestFilesProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  files: readonly LargestFile[];
  order?: LargestFilesOrder;
  defaultOrder?: LargestFilesOrder;
  onOrderChange?: (order: LargestFilesOrder) => void;
  preview?: boolean;
};

export function LargestFiles({
  files,
  order,
  defaultOrder = "largest",
  onOrderChange,
  preview = false,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: LargestFilesProps) {
  const locale = useLocale();
  const [localOrder, setLocalOrder] = useState<LargestFilesOrder>(defaultOrder);
  const boardOrder = largestOrders.find(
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
  const emptyMessage = "No stored files";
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
      <ul className={css.largestList} aria-label="Largest files">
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
                  {String(file.versionCount)}{" "}
                  {file.versionCount === 1 ? "version" : "versions"}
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
        <p className={css.reclaimable}>Reclaimable: {reclaimable}</p>
      )}
    </>
  ) : null;
  if (preview) return rows ?? <p>{emptyMessage}</p>;
  return (
    <WidgetFrame
      {...frameProps}
      className={className}
      cardClassName={cardClassName}
      title="Largest files"
      icon={ChartColumnIncreasing}
      size={frameSize}
      state={frameState}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: largestOrders,
          onChange(value) {
            const next = largestOrders.find(
              (option) => option.value === value,
            )?.value;
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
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

function acceptedFacts(result: AcceptedResult) {
  const count = `${String(result.files.length)} ${result.files.length === 1 ? "file" : "files"}`;
  return result.age ? `${count} · ${result.age}` : count;
}

export type AcceptedLatelyOrder = (typeof acceptedOrders)[number]["value"];

export type AcceptedLatelyProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  items: readonly AcceptedResult[];
  order?: AcceptedLatelyOrder;
  defaultOrder?: AcceptedLatelyOrder;
  onOrderChange?: (order: AcceptedLatelyOrder) => void;
  preview?: boolean;
};

export function AcceptedLately({
  items,
  order,
  defaultOrder = "recent",
  onOrderChange,
  preview = false,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: AcceptedLatelyProps) {
  const [localOrder, setLocalOrder] =
    useState<AcceptedLatelyOrder>(defaultOrder);
  const boardOrder = acceptedOrders.find(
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
        collator.compare(a.goal, b.goal) ||
        a.acceptedDays - b.acceptedDays ||
        collator.compare(a.name, b.name)
      );
    if (activeOrder === "by-agent")
      return (
        collator.compare(a.agent, b.agent) ||
        a.acceptedDays - b.acceptedDays ||
        collator.compare(a.name, b.name)
      );
    return a.acceptedDays - b.acceptedDays || collator.compare(a.name, b.name);
  });
  const emptyMessage = "Nothing accepted in 30 days";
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
        title="Accepted lately"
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
                    {acceptedFacts(result)}
                  </span>
                  <span className={css.acceptedBy}>
                    Accepted by
                    <ActorMark actor={result.accepter} />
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
      title="Accepted lately"
      icon={BadgeCheck}
      size={frameSize}
      state={frameState}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: acceptedOrders,
          onChange(value) {
            const next = acceptedOrders.find(
              (option) => option.value === value,
            )?.value;
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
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

export type ByGoalOrder = (typeof goalOrders)[number]["value"];

export type ByGoalProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  goals: readonly GoalRow[];
  order?: ByGoalOrder;
  defaultOrder?: ByGoalOrder;
  onOrderChange?: (order: ByGoalOrder) => void;
  preview?: boolean;
};

export function ByGoal({
  goals,
  order,
  defaultOrder = "review",
  onOrderChange,
  preview = false,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: ByGoalProps) {
  const t = useTranslations();
  const [localOrder, setLocalOrder] = useState<ByGoalOrder>(defaultOrder);
  const boardOrder = goalOrders.find(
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
        collator.compare(a.name, b.name)
      );
    if (activeOrder === "recent")
      return (
        a.recentDays - b.recentDays ||
        b.toReview - a.toReview ||
        collator.compare(a.name, b.name)
      );
    return (
      b.toReview - a.toReview ||
      b.returned - a.returned ||
      total(b) - total(a) ||
      collator.compare(a.name, b.name)
    );
  });
  const emptyMessage = "No goals yet";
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
      { id: "to-review", label: "to review", value: row.toReview },
      { id: "returned", label: "returned", value: row.returned },
      { id: "accepted", label: "accepted", value: row.accepted },
      { id: "delivered", label: "delivered", value: row.delivered },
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
              name={`${row.name} checks`}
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
        name="Requested files by goal"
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
      title="By goal"
      icon={Target}
      size={frameSize}
      state={frameState}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: goalOrders,
          onChange(value) {
            const next = goalOrders.find(
              (option) => option.value === value,
            )?.value;
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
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

export type SinceYouLookedOrder = (typeof sinceOrders)[number]["value"];

export type SinceYouLookedWidgetProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  changes: SinceLooked;
  order?: SinceYouLookedOrder;
  defaultOrder?: SinceYouLookedOrder;
  onOrderChange?: (order: SinceYouLookedOrder) => void;
  preview?: boolean;
};

function sincePartLabel(
  kind: (typeof sinceKinds)[number],
  count: number,
): string {
  return count === 1 ? kind.one : kind.label;
}

function sinceParts(row: SinceGoal): StackedBarPart[] {
  return sinceKinds.map((kind) => {
    const count = row[kind.id];
    return {
      id: kind.id,
      label: sincePartLabel(kind, count),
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
  preview = false,
  size = "S",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: SinceYouLookedWidgetProps) {
  const [localOrder, setLocalOrder] =
    useState<SinceYouLookedOrder>(defaultOrder);
  const boardOrder = sinceOrders.find(
    ({ value }) => value === menu?.order?.value,
  );
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const frameSize: WidgetFrameSize = preview ? "S" : size;
  const goals = changes.goals.filter((goal) => sinceTotal(goal) > 0);
  const emptyMessage = "Nothing new since you looked";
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
    (a, b) => sinceTotal(b) - sinceTotal(a) || collator.compare(a.name, b.name),
  );
  const aggregate = sinceParts(
    sinceKinds.reduce<SinceGoal>(
      (totals, kind) => ({
        ...totals,
        [kind.id]: goals.reduce((sum, goal) => sum + goal[kind.id], 0),
      }),
      {
        id: "all",
        name: "All changes",
        newFiles: 0,
        newVersions: 0,
        verdicts: 0,
      },
    ),
  );
  const legend = (
    <ul className={css.sinceLegend} aria-label="Changes by kind">
      {sinceKinds.map((kind) => {
        const count = goals.reduce((sum, goal) => sum + goal[kind.id], 0);
        if (!count) return null;
        return (
          <li key={kind.id}>
            <i data-tone={kind.tone} aria-hidden="true" />
            <b>{count}</b> {sincePartLabel(kind, count)}
          </li>
        );
      })}
    </ul>
  );
  const goalRows = sorted.slice(0, sinceLimit[frameSize]).map((goal) => (
    <li key={goal.id} className={css.sinceRow}>
      <span className={css.sinceGoal}>{goal.name}</span>
      <StackedBar
        name={`${goal.name}, changes`}
        variant="state"
        legend={false}
        parts={sinceParts(goal)}
      />
    </li>
  ));
  const kindRows: BarListRow[] = sinceKinds
    .map((kind) => ({
      id: kind.id,
      label: kind.label.charAt(0).toUpperCase() + kind.label.slice(1),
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
      <ul className={css.sinceNewest} aria-label="Newest files">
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
            name="Since you looked, by kind"
            variant="state"
            legend={false}
            parts={aggregate}
          />
          {legend}
        </div>
      ) : (
        <div className={css.sinceChart}>
          {activeOrder === "by-kind" ? (
            <BarList name="Since you looked, by kind" rows={kindRows} />
          ) : (
            <ul className={css.sinceRows} aria-label="Since you looked by goal">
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
      title="Since you looked"
      icon={History}
      size={frameSize}
      state={frameState}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: sinceOrders,
          onChange(value) {
            const next = sinceOrders.find(
              (option) => option.value === value,
            )?.value;
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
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

export type RecentFilesOrder = (typeof recentOrders)[number]["value"];

export type RecentFilesProps = Omit<
  WidgetFrameProps,
  "children" | "title" | "icon" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  files: readonly RecentFile[];
  order?: RecentFilesOrder;
  defaultOrder?: RecentFilesOrder;
  onOrderChange?: (order: RecentFilesOrder) => void;
  preview?: boolean;
};

export function RecentFiles({
  files,
  order,
  defaultOrder = "recent",
  onOrderChange,
  preview = false,
  size = "M",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: RecentFilesProps) {
  const [localOrder, setLocalOrder] = useState<RecentFilesOrder>(defaultOrder);
  const boardOrder = recentOrders.find(
    ({ value }) => value === menu?.order?.value,
  );
  const activeOrder = boardOrder?.value ?? order ?? localOrder;
  const frameSize: WidgetFrameSize = preview ? "S" : size;
  const visible =
    activeOrder === "for-you"
      ? files.filter((file) => file.madeForReader)
      : files;
  const sorted = visible.toSorted(
    (a, b) => a.minutes - b.minutes || collator.compare(a.title, b.title),
  );
  const emptyMessage = "Files you open appear here";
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
      title="Your recent files"
      items={shown.map((file) => ({
        id: file.id,
        title: file.title,
        preview: file.preview,
        note:
          activeOrder === "for-you" && file.madeForReader
            ? "for you"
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
      title="Your recent files"
      icon={Clock}
      size={frameSize}
      state={frameState}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: recentOrders,
          onChange(value) {
            const next = recentOrders.find(
              (option) => option.value === value,
            )?.value;
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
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

export type KindOrder = (typeof kindOrders)[number]["value"];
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
  preview?: boolean;
};

export function Kinds({
  kinds,
  order,
  defaultOrder = "largest",
  onOrderChange,
  preview = false,
  size = "S",
  state,
  menu,
  className,
  cardClassName,
  ...frameProps
}: KindsProps) {
  const locale = useLocale();
  const [localOrder, setLocalOrder] = useState<KindOrder>(defaultOrder);
  const [mode, setMode] = useState<KindMode>("count");
  const boardOrder = kindOrders.find(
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
        collator.compare(a.label, b.label) ||
        collator.compare(a.sublabel ?? "", b.sublabel ?? "") ||
        collator.compare(a.id, b.id)
      );
    return metric(b) - metric(a) || collator.compare(a.label, b.label);
  });
  const emptyMessage = "No files yet";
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
            aria-label="Count or size"
            size={frameSize === "phone" ? "touch" : undefined}
            value={mode}
            onValueChange={(value) => {
              if (value === "count" || value === "size") setMode(value);
            }}
          >
            <SegmentedControlItem value="count">Count</SegmentedControlItem>
            <SegmentedControlItem value="size">Size</SegmentedControlItem>
          </SegmentedControl>
        </div>
      )}
      <BarList
        name={mode === "size" ? "File kinds by size" : "File kinds by count"}
        unit={unit}
        rows={barRows}
        rowsClassName={css.kindRows}
      />
      {more > 0 && <p className={css.kindsMore}>+ {more}</p>}
    </div>
  ) : null;
  if (preview) return body ?? <p>{emptyMessage}</p>;
  return (
    <WidgetFrame
      {...frameProps}
      className={className}
      cardClassName={cardClassName}
      title="Kinds"
      icon={Layers}
      size={frameSize}
      state={frameState}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: kindOrders,
          onChange(value) {
            const next = kindOrders.find(
              (option) => option.value === value,
            )?.value;
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
    >
      {body}
    </WidgetFrame>
  );
}
