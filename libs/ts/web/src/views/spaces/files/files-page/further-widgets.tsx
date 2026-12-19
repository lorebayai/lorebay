"use client";

import { AgentMark, type AgentMarkProps } from "@lorebay/ui/agent-mark";
import { FileShelf } from "@lorebay/ui/file-shelf";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import { formatStorage } from "@lorebay/ui/storage-bar";
import { Tag } from "@lorebay/ui/tag";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSize,
} from "@lorebay/ui/widget-frame";
import { Check, ChartColumnIncreasing, FilePenLine } from "lucide-react";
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
const draftLimit = { S: 3, M: 5, L: 8, phone: 5 } as const;
const largestLimit = { S: 3, M: 5, L: 8, phone: 5 } as const;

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

function draftEmptyState(
  state: WidgetFrameProps["state"],
  message: string,
): WidgetFrameProps["state"] {
  if (state?.kind === "empty") return { ...state, message };
  if (state?.kind === "loading") return { shape: "rows", ...state };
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
      ? draftEmptyState(state, emptyMessage)
      : state?.kind === "loading"
        ? { ...state, kind: "loading" as const, shape: "rows" as const }
        : drafts.length === 0 && (!state || state.kind === "ready")
          ? { kind: "empty" as const, message: emptyMessage }
          : state;
  const showRows =
    drafts.length > 0 &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");
  const shown = sorted.slice(0, draftLimit[frameSize]);
  return (
    <WidgetFrame
      {...frameProps}
      className={className}
      cardClassName={cardClassName}
      title="Drafts"
      icon={FilePenLine}
      size={frameSize}
      state={frameState}
      menu={
        preview
          ? undefined
          : {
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
            }
      }
    >
      {showRows && (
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
      )}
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
    files.reduce((total, file) => total + file.reclaimableBytes, 0) / gigabyte,
  );
  const emptyMessage = "No stored files";
  const frameState =
    state?.kind === "empty"
      ? draftEmptyState(state, emptyMessage)
      : state?.kind === "loading"
        ? { ...state, kind: "loading" as const, shape: "rows" as const }
        : files.length === 0 && (!state || state.kind === "ready")
          ? { kind: "empty" as const, message: emptyMessage }
          : state;
  const showRows =
    files.length > 0 &&
    (!frameState || frameState.kind === "ready" || frameState.kind === "stale");
  const shown = sorted.slice(0, largestLimit[frameSize]);
  return (
    <WidgetFrame
      {...frameProps}
      className={className}
      cardClassName={cardClassName}
      title="Largest files"
      icon={ChartColumnIncreasing}
      size={frameSize}
      state={frameState}
      menu={
        preview
          ? undefined
          : {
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
            }
      }
    >
      {showRows && (
        <>
          <ul className={css.largestList} aria-label="Largest files">
            {shown.map((file) => (
              <li key={file.id} className={css.largestRow}>
                <span className={css.largestThumb}>
                  <FileThumbnail preview={file.preview} size="xs" />
                </span>
                <span className={css.largestCopy}>
                  <span className={css.largestHead}>
                    <strong className={css.largestTitle}>{file.title}</strong>
                    <span className={css.largestSize}>
                      {formatStorage(file.bytes / gigabyte)}
                    </span>
                  </span>
                  <span className={css.largestBar} aria-hidden="true">
                    <span
                      style={{
                        inlineSize: `${String(
                          Math.max(
                            4,
                            Math.round((file.bytes / maxBytes) * 100),
                          ),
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
          {frameSize === "L" && shown.length > 0 && (
            <p className={css.reclaimable}>Reclaimable: {reclaimable}</p>
          )}
        </>
      )}
    </WidgetFrame>
  );
}
