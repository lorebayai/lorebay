import { useTranslations } from "#translator";
import { Column, type TrailItem } from "@lorebay/ui/column";
import { useFormats } from "@lorebay/ui/format";
import { PathBar } from "@lorebay/ui/spine";
import type { ReactNode } from "react";
import { useWebSettings } from "../../../../shell/web-settings";
import {
  compareNames,
  countsFor,
  entryCount,
  listedEntries,
  syntheticRulesFolderId,
  totalReads,
  type Entry,
  type Folder,
  type KnowledgeOrder,
} from "./model";
import styles from "./knowledge-view.module.css";

export interface ColumnOptions {
  canReview: boolean;
  canSeeProposed: boolean;
  activity: boolean;
  asOf?: string;
  availableEntries: ReadonlySet<string>;
}

export function trailEntry(
  item: Entry,
  options: ColumnOptions,
): Extract<TrailItem, { kind: "entry" }> {
  return {
    kind: "entry",
    id: item.id,
    name: item.name,
    proposed: item.proposed,
    counts: countsFor(
      item,
      options.canReview,
      options.activity,
      options.asOf,
      options.availableEntries,
    ),
  };
}

function knowledgeItems(
  folder: Folder,
  depth: number,
  options: ColumnOptions,
  order: KnowledgeOrder,
  compare: (a: string, b: string) => number,
  selectedEntryId?: string,
) {
  const children = [...folder.folders].sort(
    (a, b) =>
      Number(b.id === syntheticRulesFolderId) -
        Number(a.id === syntheticRulesFolderId) || compareNames(a, b, compare),
  );
  const projectedRules =
    depth === 0
      ? new Set(
          folder.folders
            .find(({ id }) => id === syntheticRulesFolderId)
            ?.entries.map(({ id }) => id),
        )
      : new Set<string>();
  const entries = listedEntries(folder, options.canSeeProposed)
    .filter(({ id }) => !projectedRules.has(id) || selectedEntryId === id)
    .map((item) => trailEntry(item, options));
  const byId = new Map(folder.entries.map((item) => [item.id, item]));
  const date = (item: Entry) =>
    Date.parse(item.changedAt ?? item.approver?.isoDate ?? "") || 0;
  const attention = ({ counts }: TrailItem) =>
    counts.review ? 3 : counts.fix ? 2 : counts.new ? 1 : 0;
  const score = (item: TrailItem) => {
    const record = byId.get(item.id);
    if (!record) return 0;
    if (order === "attention") return attention(item);
    if (order === "recent") return date(record);
    return order === "reads" ? totalReads(record) : 0;
  };
  entries.sort((a, b) => score(b) - score(a) || compareNames(a, b, compare));
  const folders = children.map(
    (child): Extract<TrailItem, { kind: "folder" }> => ({
      kind: "folder",
      id: child.id,
      name: child.name,
      hue: child.hue,
      total: entryCount(child),
      counts: countsFor(
        child,
        options.canReview,
        options.activity,
        options.asOf,
        options.availableEntries,
      ),
    }),
  );

  return { folders, entries };
}

export function KnowledgeColumn({
  folder,
  depth,
  path,
  levels,
  entry,
  opened,
  options,
  tight,
  order = "name",
  phone,
  onStep,
  onForward,
  onOpen,
  reading,
  limit,
  facts,
  rowHref,
}: {
  folder: Folder;
  depth: number;
  path: readonly string[];
  levels: readonly Folder[];
  entry?: Entry;
  opened?: number;
  options: ColumnOptions;
  tight: boolean;
  order?: KnowledgeOrder;
  phone?: boolean;
  onStep: (depth: number, keyboard?: boolean) => void;
  onForward?: (depth: number) => void;
  onOpen: (
    folder: Folder,
    depth: number,
    item: TrailItem,
    keyboard: boolean,
  ) => void;
  reading?: ReactNode;
  limit?: ReactNode;
  /** A phone folder's figures, under the path that names it. */
  facts?: ReactNode;
  rowHref?: (
    folder: Folder,
    depth: number,
    item: TrailItem,
  ) => string | undefined;
}) {
  const t = useTranslations();
  const format = useFormats();
  const pageSize = useWebSettings().lists.knowledgeRows;
  const atEnd = depth === path.length;
  const { folders, entries } = knowledgeItems(
    folder,
    depth,
    options,
    order,
    format.compare,
    atEnd ? entry?.id : undefined,
  );
  return (
    <Column
      root={depth === 0}
      id={folder.id}
      name={folder.name}
      items={[...folders, ...entries]}
      letterHeadings={order === "name"}
      pageSize={pageSize}
      tight={tight}
      phone={phone}
      chosen={path[depth] ?? (atEnd ? entry?.id : undefined)}
      opened={opened}
      hrefFor={rowHref && ((item) => rowHref(folder, depth, item))}
      onBack={
        depth || (atEnd && entry)
          ? () => {
              onStep(phone && entry ? depth : Math.max(0, depth - 1), true);
            }
          : undefined
      }
      onForward={
        onForward &&
        (() => {
          onForward(depth);
        })
      }
      onOpen={(item, keyboard) => {
        onOpen(folder, depth, item, keyboard);
      }}
      reading={phone ? reading : undefined}
      beforeRows={
        phone && depth > 0 ? (
          <>
            <PathBar
              levels={levels}
              count={facts ? undefined : entryCount(folder)}
              onStep={onStep}
            />
            {facts && <div className={styles.folderFacts}>{facts}</div>}
            {limit}
          </>
        ) : (
          limit
        )
      }
      afterRows={
        phone && !entries.length && !folders.length ? (
          <p className={styles.note}>{t("web.library.column.emptyFolder")}</p>
        ) : undefined
      }
    />
  );
}
