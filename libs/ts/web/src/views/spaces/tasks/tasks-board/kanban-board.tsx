"use client";

import { useTranslations } from "#translator";
import { Card } from "@lorebay/ui/card";
import { useFormats } from "@lorebay/ui/format";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import type { Translate } from "@lorebay/ui/messages";
import { Tile } from "@lorebay/ui/tile";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ChevronLeft, ChevronRight, Ellipsis, Target } from "lucide-react";
import {
  useCallback,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type UIEvent,
} from "react";
import { FileThumbnail } from "@lorebay/ui/file-thumbnail";
import { Agent, Face } from "@lorebay/ui/space-list";
import { useWebSettings } from "../../../../shell/web-settings";
import {
  isWaitingOnReader,
  taskStatusLabel,
} from "../tasks-list/task-appearance";
import {
  groupLabel,
  resultKind,
  type Task,
} from "../tasks-list/tasks-list-model";
import {
  useReviewDrag,
  type DragPreview,
  type ReviewMove,
} from "@lorebay/ui/review-drag";
import { showScrollEdges } from "@lorebay/ui/scroll-edges";
import css from "./kanban.module.css";

export type GroupBy = "status" | "agent" | "goal";

export type KanbanColumn = {
  id: string;
  label: string;
  tasks: readonly Task[];
  agent?: string;
};

export type KanbanBoardProps = {
  columns: readonly KanbanColumn[];
  groupBy: GroupBy;
  selectedId?: string;
  anchorTaskKey?: string;
  unseen?: ReadonlySet<string>;
  currentReader: string;
  currentReaderId?: string;
  onOpen: (id: string, trigger?: HTMLButtonElement) => void;
  onDecision: (
    id: string,
    move: ReviewMove,
    version: number,
    trigger?: HTMLButtonElement,
  ) => void;
  onShowCanceled: () => void;
  canceledCount: number;
  dragEnabled: boolean;
  preview?: DragPreview;
  initialFolded?: boolean;
  folds?: FoldPreference;
  onFolds?: (value: FoldPreference) => void;
  canReview: (task: Task) => boolean;
  settledId?: string;
};

type Drag = ReturnType<typeof useReviewDrag>;
type Foldable = "planned" | "done";
export type FoldPreference = Partial<Record<Foldable, boolean>>;

const columnWidth = 236;
const maxColumnWidth = 360;
const columnGap = 12;
const statusColumnCount = 5;
const railWidth = 44;
const donePreview = 5;
const agentGroups = ["failed", "returned", "working"] as const;

function isFoldable(id: string | undefined): id is Foldable {
  return id === "planned" || id === "done";
}

const isolate = (value: string) => `\u2068${value}\u2069`;

function oldestReview(t: Translate, tasks: readonly Task[]) {
  const age = Math.max(0, ...tasks.map((task) => task.minutes ?? 0));
  if (age < 1) return;
  const [count, unit] =
    age >= 1440
      ? [Math.floor(age / 1440), "day"]
      : age >= 60
        ? [Math.floor(age / 60), "hour"]
        : [age, "minute"];
  return t("web.taskBoard.board.oldestReview", { unit, count });
}

function ColumnMark({
  column,
  groupBy,
  currentReader,
  currentReaderId,
}: {
  column: KanbanColumn;
  groupBy: GroupBy;
  currentReader: string;
  currentReaderId?: string;
}) {
  if (column.agent)
    return <Agent name={column.agent} {...column.tasks[0]?.agentInfo} />;
  if (groupBy === "goal") {
    return column.id.toLowerCase() === "unfiled" ? null : (
      <Target className={css.goalMark} size={16} aria-hidden="true" />
    );
  }
  const attention =
    (column.id === "waiting" || column.id === "review") &&
    column.tasks.some((task) =>
      isWaitingOnReader(task, currentReader, currentReaderId),
    );
  return (
    <span
      className={css.dot}
      data-status={column.id}
      data-attention={attention || undefined}
      aria-hidden="true"
    />
  );
}

export function CardAgent({
  name,
  info,
}: {
  name: string;
  info?: Task["agentInfo"];
}) {
  const agent = info;
  const tone =
    agent?.tint === 2 ? "tint-2" : agent?.tint === 3 ? "tint-3" : "tint-1";
  return (
    <span className={css.cardAgent}>
      <Tile
        size="sm"
        tone={tone}
        letter={Array.from(agent?.bareName ?? name)[0] ?? "?"}
      />
      <span className={css.agentName} dir="auto">
        {name}
      </span>
      {agent?.harness && (
        <HarnessLogo
          harness={agent.harness}
          namedBy={agent.bareName ?? name}
          presentation="nested"
        />
      )}
    </span>
  );
}

function cardStatus(t: Translate, task: Task) {
  switch (task.status) {
    case "failed":
      return taskStatusLabel(t, "failed");
    case "quiet":
      return task.reason;
    case "returned":
      return taskStatusLabel(t, "returned");
  }
}

function pullNote(t: Translate, task: Task) {
  if (task.group === "waiting") return t("web.taskBoard.board.pullWaiting");
  if (task.group === "review") return t("web.taskBoard.board.pullReview");
  if (task.group === "done") return t("web.taskBoard.board.pullDone");
  if (task.status === "failed") return t("web.taskBoard.board.pullFailed");
  return t("web.taskBoard.board.pullAgent", { agent: isolate(task.agent) });
}

function TaskCard({
  task,
  currentReader,
  currentReaderId,
  showStatus,
  unseen,
  selected,
  settled,
  tabIndex,
  canReview,
  drag,
  onFocus,
  onOpen,
  onDecision,
}: {
  task: Task;
  currentReader: string;
  currentReaderId?: string;
  showStatus: boolean;
  unseen: boolean;
  selected: boolean;
  settled: boolean;
  tabIndex: number;
  canReview: boolean;
  drag: Drag;
  onFocus: () => void;
  onOpen: KanbanBoardProps["onOpen"];
  onDecision: KanbanBoardProps["onDecision"];
}) {
  const t = useTranslations();
  const format = useFormats();
  const openRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLButtonElement>(null);
  const [menuOpen, setMenuOpen] = useState(false);
  const waiting = task.group === "waiting";
  const title = waiting ? (task.ask ?? task.reason) : task.title;
  const status = showStatus ? cardStatus(t, task) : undefined;
  const detail = waiting
    ? task.title
    : task.group === "done"
      ? (task.result ?? task.reason)
      : task.reason;
  const clue = detail === status ? undefined : detail;
  const waiter = waiting ? task.waiter : undefined;
  const cover = task.group === "review" && !!task.result && task.cover !== null;
  const version = task.version;
  const blockedNote =
    drag.blocked?.taskKey === task.key ? drag.blocked.message : undefined;

  return (
    <li
      {...drag.cardProps(task.key, canReview, pullNote(t, task))}
      className={css.cardItem}
      data-settled={settled || undefined}
      data-menu-open={menuOpen || undefined}
      data-unseen={unseen || undefined}
    >
      <Card
        variant="board-task"
        render={<button ref={openRef} type="button" />}
        data-kanban-card-open={task.key}
        data-task-anchor={task.key}
        aria-current={selected || undefined}
        aria-keyshortcuts={canReview ? "Shift+F10" : undefined}
        tabIndex={tabIndex}
        title={t("web.taskBoard.board.cardTitle", {
          key: isolate(task.key),
          title: isolate(title),
        })}
        onFocus={onFocus}
        onClick={() => {
          onOpen(task.key, openRef.current ?? undefined);
        }}
        onKeyDown={(event) => {
          if (
            canReview &&
            (event.key === "ContextMenu" ||
              (event.shiftKey && event.key === "F10"))
          ) {
            event.preventDefault();
            menuRef.current?.focus({ preventScroll: true });
            menuRef.current?.click();
          }
        }}
      >
        {cover && (
          <span className={css.cover}>
            {task.facts?.length ? (
              <span className={css.planCover} aria-hidden="true">
                <span className={css.planPage}>
                  {task.facts.map(({ label, value }) => (
                    <span className={css.fact} key={label}>
                      <strong>{label}</strong> {value}
                    </span>
                  ))}
                </span>
              </span>
            ) : (
              <FileThumbnail
                fit="wide"
                preview={
                  task.cover ?? {
                    kind: "cover",
                    file: { kind: resultKind(task.result) },
                  }
                }
              />
            )}
          </span>
        )}
        <span
          className={css.cardHeading}
          data-clear-menu={(canReview && !cover) || undefined}
        >
          <span className={css.title} dir="auto">
            {title}
          </span>
        </span>
        {(status || clue) && (
          <span className={css.detailLine}>
            {status && (
              <span className={css.cardStatus}>
                <span
                  className={css.dot}
                  data-status={task.status}
                  aria-hidden="true"
                />
                <span>{status}</span>
              </span>
            )}
            {clue && (
              <span className={css.detail} dir="auto">
                {clue}
              </span>
            )}
          </span>
        )}
        <span className={css.foot}>
          <CardAgent name={task.agent} info={task.agentInfo} />
          {waiter && (
            <span className={css.waiter}>
              {isWaitingOnReader(task, currentReader, currentReaderId) ? (
                t("web.taskBoard.board.you")
              ) : (
                <Face name={waiter} size="sm" />
              )}
            </span>
          )}
          {task.age && (
            <span className={css.age}>
              <bdi>{task.age}</bdi>
            </span>
          )}
        </span>
        {blockedNote && (
          <span className={css.pullNote} aria-hidden="true">
            {blockedNote}
          </span>
        )}
        {unseen && (
          <VisuallyHidden>
            {t("web.taskBoard.board.changedSinceLooked")}
          </VisuallyHidden>
        )}
      </Card>
      {canReview && version !== undefined && (
        <div className={css.cardMenu} data-drag-ignore>
          <Menu open={menuOpen} onOpenChange={setMenuOpen}>
            <MenuTrigger
              ref={menuRef}
              tabIndex={tabIndex}
              render={
                <IconButton
                  className={css.menuButton}
                  icon={Ellipsis}
                  label={t("web.taskBoard.board.reviewActionsFor", {
                    title: isolate(task.title),
                  })}
                />
              }
            />
            <MenuContent
              align="end"
              variant="compact"
              aria-label={t("web.taskBoard.board.reviewActions")}
            >
              {task.mayAccept && (
                <MenuItem
                  onSelect={() => {
                    onDecision(
                      task.key,
                      "accept",
                      version,
                      openRef.current ?? undefined,
                    );
                  }}
                >
                  {t("web.taskBoard.board.acceptVersion", {
                    version: format.number(version, { useGrouping: false }),
                  })}
                </MenuItem>
              )}
              <MenuItem
                onSelect={() => {
                  onDecision(
                    task.key,
                    "changes",
                    version,
                    openRef.current ?? undefined,
                  );
                }}
              >
                {t("web.taskBoard.board.requestChanges")}
              </MenuItem>
            </MenuContent>
          </Menu>
        </div>
      )}
    </li>
  );
}

function Lane({
  column,
  id,
  groupBy,
  currentReader,
  currentReaderId,
  folded,
  selectedId,
  anchorTaskKey,
  unseen,
  settledId,
  focusId,
  drag,
  canReview,
  onFocusCard,
  onOpen,
  onDecision,
  onFold,
  dragVersion,
}: {
  column: KanbanColumn;
  id: string;
  groupBy: GroupBy;
  currentReader: string;
  currentReaderId?: string;
  folded: boolean;
  selectedId?: string;
  anchorTaskKey?: string;
  unseen?: ReadonlySet<string>;
  settledId?: string;
  focusId?: string;
  drag: Drag;
  canReview: KanbanBoardProps["canReview"];
  onFocusCard: (id: string) => void;
  onOpen: KanbanBoardProps["onOpen"];
  onDecision: KanbanBoardProps["onDecision"];
  onFold?: () => void;
  dragVersion?: number;
}) {
  const t = useTranslations();
  const format = useFormats();
  const pageSize = useWebSettings().lists.rows;
  const bodyRef = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(pageSize);
  const [doneExpanded, setDoneExpanded] = useState(false);
  const moreFocus = useRef(false);
  const settled = column.id === "done";
  const cardToReveal = selectedId ?? anchorTaskKey;
  const anchorIndex = cardToReveal
    ? column.tasks.findIndex((task) => task.key === cardToReveal)
    : -1;
  const anchorPageSize = Math.ceil((anchorIndex + 1) / pageSize) * pageSize;
  const previewDone = settled && !doneExpanded && anchorIndex < donePreview;
  const visibleCount = previewDone
    ? donePreview
    : Math.max(visible, anchorPageSize);
  const target =
    groupBy === "status" && (column.id === "done" || column.id === "agents")
      ? column.id
      : undefined;
  const dragLabel =
    drag.active && target && drag.canTarget(target)
      ? target === "done"
        ? t("web.taskBoard.board.acceptVersion", {
            version:
              dragVersion === undefined
                ? ""
                : format.number(dragVersion, { useGrouping: false }),
          })
        : t("web.taskBoard.board.requestChanges")
      : undefined;
  const oldest =
    column.id === "review" ? oldestReview(t, column.tasks) : undefined;
  const moreDone = previewDone ? column.tasks.length - donePreview : 0;
  const shownTasks = column.tasks.slice(0, visibleCount);
  const sections =
    groupBy === "status" && column.id === "agents"
      ? agentGroups
          .map((group) => ({
            group,
            count: column.tasks.filter((task) => task.group === group).length,
            tasks: shownTasks.filter((task) => task.group === group),
          }))
          .filter(({ count }) => count > 0)
      : undefined;

  const renderCards = (tasks: readonly Task[], showStatus = true) => (
    <ul className={css.cards} role="list">
      {tasks.map((task) => (
        <TaskCard
          key={task.key}
          task={task}
          currentReader={currentReader}
          currentReaderId={currentReaderId}
          showStatus={showStatus}
          unseen={unseen?.has(task.key) ?? false}
          selected={task.key === selectedId}
          settled={task.key === settledId}
          canReview={canReview(task)}
          tabIndex={task.key === focusId ? 0 : -1}
          drag={drag}
          onFocus={() => {
            onFocusCard(task.key);
          }}
          onOpen={onOpen}
          onDecision={onDecision}
        />
      ))}
    </ul>
  );

  const loadNext = () => {
    const body = bodyRef.current;
    if (!body || previewDone || visible >= column.tasks.length) return;
    if (body.scrollHeight - body.scrollTop - body.clientHeight < 128) {
      setVisible((current) =>
        Math.min(current + pageSize, column.tasks.length),
      );
    }
  };

  useLayoutEffect(() => {
    const body = bodyRef.current;
    if (!body || previewDone || visible >= column.tasks.length) return;
    if (body.scrollHeight - body.clientHeight < 128) {
      setVisible((current) =>
        Math.min(current + pageSize, column.tasks.length),
      );
    }
  }, [column.tasks.length, pageSize, previewDone, visible]);

  useLayoutEffect(() => {
    const frame = requestAnimationFrame(() => {
      if (settled && anchorIndex >= donePreview) {
        setDoneExpanded(true);
        setVisible((current) => Math.max(current, donePreview + pageSize));
      }
      if (anchorPageSize > pageSize)
        setVisible((current) => Math.max(current, anchorPageSize));
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [anchorIndex, anchorPageSize, pageSize, settled]);

  useLayoutEffect(() => {
    if (!moreFocus.current || !doneExpanded) return;
    moreFocus.current = false;
    const next = bodyRef.current?.querySelectorAll<HTMLButtonElement>(
      "[data-kanban-card-open]",
    )[donePreview];
    next?.focus();
  }, [doneExpanded]);

  const mark = (
    <ColumnMark
      column={column}
      groupBy={groupBy}
      currentReader={currentReader}
      currentReaderId={currentReaderId}
    />
  );
  return (
    <section
      {...drag.laneProps(target)}
      id={id}
      className={css.column}
      data-kanban-column={column.id}
      data-folded={folded || undefined}
      data-drop-label={!!dragLabel || undefined}
      aria-labelledby={id + "-heading"}
    >
      {folded ? (
        <h2 id={id + "-heading"} className={css.foldedHeading}>
          <button
            type="button"
            className={css.foldedButton}
            onClick={onFold}
            aria-expanded="false"
            title={t("web.taskBoard.board.expandColumn", {
              name: isolate(column.label),
            })}
          >
            {mark}
            <span className={css.foldedLabel} dir="auto">
              {column.label}
            </span>
            <span className={css.count}>
              {format.number(column.tasks.length)}
            </span>
            <Icon icon={ChevronRight} />
          </button>
        </h2>
      ) : (
        <>
          <header className={css.heading}>
            <div className={css.headingLine}>
              <div className={css.headingName}>
                {mark}
                <h2 id={id + "-heading"} dir="auto">
                  {dragLabel ?? column.label}
                </h2>
              </div>
              {!dragLabel && (
                <span className={css.headingFacts}>
                  <span
                    className={css.count}
                    aria-label={t("web.taskBoard.board.columnTaskCount", {
                      count: column.tasks.length,
                    })}
                  >
                    {format.number(column.tasks.length)}
                  </span>
                  {oldest && <span className={css.oldest}>{oldest}</span>}
                </span>
              )}
              {onFold && !dragLabel && (
                <button
                  type="button"
                  className={css.foldButton}
                  aria-label={t("web.taskBoard.board.foldColumn", {
                    name: isolate(column.label),
                  })}
                  aria-expanded="true"
                  onClick={onFold}
                >
                  <Icon icon={ChevronLeft} />
                </button>
              )}
            </div>
          </header>
          <div
            className={css.columnBody}
            ref={bodyRef}
            onScroll={loadNext}
            data-kanban-column-body
          >
            {sections && sections.length > 1
              ? sections
                  .filter(({ tasks }) => tasks.length > 0)
                  .map(({ group, count, tasks }) => (
                    <div className={css.subgroup} key={group}>
                      <h3 className={css.subgroupHeading}>
                        {groupLabel(t, group)}{" "}
                        <span className={css.count}>
                          {format.number(count)}
                        </span>
                      </h3>
                      {renderCards(tasks, group !== "returned")}
                    </div>
                  ))
              : renderCards(shownTasks)}
            {moreDone > 0 && (
              <button
                type="button"
                className={css.more}
                onClick={() => {
                  moreFocus.current = true;
                  setDoneExpanded(true);
                  setVisible((current) =>
                    Math.max(current, donePreview + pageSize),
                  );
                }}
              >
                {t("web.taskBoard.board.moreCount", { count: moreDone })}
                <Icon icon={ChevronRight} />
              </button>
            )}
          </div>
        </>
      )}
    </section>
  );
}

function lanesIn(scroller: HTMLDivElement) {
  return Array.from(
    scroller.querySelectorAll<HTMLElement>("[data-kanban-column]"),
  );
}

function isRightToLeft(element: HTMLElement) {
  return getComputedStyle(element).direction === "rtl";
}

function laneStart(scroller: HTMLDivElement, lane: HTMLElement) {
  const edge = isRightToLeft(scroller) ? "right" : "left";
  return (
    lane.getBoundingClientRect()[edge] -
    scroller.getBoundingClientRect()[edge] +
    scroller.scrollLeft
  );
}

function fitLanes(
  tracks: readonly number[],
  available: number,
  selected: number,
) {
  if (!available || selected < 0) return;
  let first = selected;
  let end = selected + 1;
  let span = tracks[selected] ?? 0;
  while (
    end < tracks.length &&
    span + columnGap + (tracks[end] ?? 0) <= available
  ) {
    span += columnGap + (tracks[end] ?? 0);
    end++;
  }
  while (
    first > 0 &&
    span + columnGap + (tracks[first - 1] ?? 0) <= available
  ) {
    first--;
    span += columnGap + (tracks[first] ?? 0);
  }
  return { first, span };
}

function cardButtons(lane?: HTMLElement) {
  return Array.from(
    lane?.querySelectorAll<HTMLButtonElement>("[data-kanban-card-open]") ?? [],
  );
}

function revealCard(scroller: HTMLDivElement, button: HTMLButtonElement) {
  const lane = button.closest<HTMLElement>("[data-kanban-column]");
  const body = button.closest<HTMLDivElement>("[data-kanban-column-body]");
  if (!lane || !body) return;
  const rail = scroller.getBoundingClientRect();
  const bounds = lane.getBoundingClientRect();
  if (bounds.left < rail.left || bounds.right > rail.right) {
    scroller.scrollLeft = laneStart(scroller, lane);
  }
  const visible = body.getBoundingClientRect();
  const card = button.getBoundingClientRect();
  if (card.top < visible.top + 4) {
    body.scrollTop += card.top - visible.top - 4;
  } else if (card.bottom > visible.bottom - 4) {
    body.scrollTop += card.bottom - visible.bottom + 4;
  }
}

export function KanbanBoard({
  columns,
  groupBy,
  selectedId,
  anchorTaskKey,
  unseen,
  currentReader,
  currentReaderId,
  onOpen,
  onDecision,
  onShowCanceled,
  canceledCount,
  dragEnabled,
  preview,
  initialFolded,
  folds,
  onFolds,
  canReview,
  settledId,
}: KanbanBoardProps) {
  const t = useTranslations();
  const id = useId();
  const scrollerRef = useRef<HTMLDivElement | null>(null);
  const positioned = useRef("");
  const lastSettled = useRef<string | undefined>(undefined);
  const lastAnchor = useRef<string | undefined>(undefined);
  const [size, setSize] = useState({ width: 0, sheet: 0 });
  const closedScroll = useRef(0);
  const openScroll = useRef(false);
  const preference = folds ?? {};
  const [manuallyFoldedBoard, setManuallyFoldedBoard] = useState<string>();
  const [expandedEmpty, setExpandedEmpty] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const [unfoldedForAnchor, setUnfoldedForAnchor] = useState<FoldPreference>(
    {},
  );
  const [focusKey, setFocusKey] = useState<string>();
  const status = groupBy === "status";
  const firstNonempty = columns.findIndex((column) => column.tasks.length > 0);
  const selectedIndex = selectedId
    ? columns.findIndex((column) =>
        column.tasks.some((task) => task.key === selectedId),
      )
    : -1;
  const anchorColumnId = anchorTaskKey
    ? columns.find((column) =>
        column.tasks.some((task) => task.key === anchorTaskKey),
      )?.id
    : undefined;
  const dragBinding = useRef<{ key: string; version: number } | undefined>(
    undefined,
  );
  const reviewTask = (key: string) =>
    columns
      .find(({ id }) => id === "review")
      ?.tasks.find((task) => task.key === key);
  const drag = useReviewDrag({
    enabled: dragEnabled && status,
    preview: size.width ? preview : undefined,
    feedbackContext: selectedId,
    canMove: (key, move) => {
      const task = reviewTask(key);
      const binding = dragBinding.current;
      if (binding?.key === key && task?.version !== binding.version)
        return false;
      return Boolean(
        task && canReview(task) && (move === "changes" || task.mayAccept),
      );
    },
    onDecision: (key, move, trigger) => {
      const binding = dragBinding.current;
      dragBinding.current = undefined;
      const task = reviewTask(key);
      if (
        binding?.key === key &&
        task?.version === binding.version &&
        canReview(task) &&
        (move !== "accept" || task.mayAccept)
      )
        onDecision(key, move, binding.version, trigger);
    },
  });
  const canFold = (column: KanbanColumn) =>
    status &&
    (isFoldable(column.id) || (!column.tasks.length && firstNonempty >= 0));
  const wouldFold = (column: KanbanColumn) => {
    if (
      !canFold(column) ||
      column.tasks.some((task) => task.key === selectedId)
    )
      return false;
    if (drag.active && (column.id === "done" || column.id === "agents"))
      return false;
    if (column.id === "done" && settledId) return false;
    if (!column.tasks.length && firstNonempty >= 0)
      return !expandedEmpty.has(column.id);
    return (
      isFoldable(column.id) &&
      (preference[column.id] ?? Boolean(initialFolded)) &&
      !unfoldedForAnchor[column.id]
    );
  };
  const populated = columns.filter((column) => column.tasks.length > 0);
  const foldContext = `${initialFolded ? "folded" : "open"}:${populated.map(({ id }) => id).join(",")}`;
  const firstOpenLane =
    manuallyFoldedBoard !== foldContext && populated.every(wouldFold)
      ? populated[0]
      : undefined;
  const isFolded = (column: KanbanColumn) =>
    column !== firstOpenLane && wouldFold(column);
  const dragScrollRef = drag.scrollProps.ref;
  const setScroller = useCallback(
    (node: HTMLDivElement | null) => {
      scrollerRef.current = node;
      dragScrollRef(node);
    },
    [dragScrollRef],
  );

  useLayoutEffect(() => {
    const region =
      scrollerRef.current?.closest<HTMLElement>("[data-task-form]");
    const sheet = region?.parentElement;
    if (!region || !sheet) return;
    const measure = () => {
      const width = region.clientWidth;
      const fullWidth = sheet.clientWidth;
      setSize((prior) =>
        prior.width === width && prior.sheet === fullWidth
          ? prior
          : { width, sheet: fullWidth },
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(region);
    observer.observe(sheet);
    return () => {
      observer.disconnect();
    };
  }, []);

  useLayoutEffect(() => {
    if (!status || !isFoldable(anchorColumnId)) return;
    const frame = requestAnimationFrame(() => {
      setUnfoldedForAnchor((current) =>
        current[anchorColumnId]
          ? current
          : { ...current, [anchorColumnId]: true },
      );
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [anchorColumnId, anchorTaskKey, status, initialFolded]);

  useLayoutEffect(() => {
    const node = scrollerRef.current;
    if (!node || !size.width || !settledId || lastSettled.current === settledId)
      return;
    const button = lanesIn(node)
      .flatMap(cardButtons)
      .find((entry) => entry.dataset.kanbanCardOpen === settledId);
    if (!button) return;
    lastSettled.current = settledId;
    revealCard(node, button);
  }, [columns, settledId, size.width]);

  useLayoutEffect(() => {
    if (!anchorTaskKey) {
      lastAnchor.current = undefined;
      return;
    }
    const node = scrollerRef.current;
    if (
      !node ||
      !size.width ||
      selectedId ||
      lastAnchor.current === anchorTaskKey
    )
      return;
    const button = node.querySelector<HTMLButtonElement>(
      `[data-task-anchor="${CSS.escape(anchorTaskKey)}"]`,
    );
    if (!button) return;
    lastAnchor.current = anchorTaskKey;
    revealCard(node, button);
    setFocusKey(anchorTaskKey);
  }, [anchorTaskKey, columns, selectedId, size.width, unfoldedForAnchor]);

  const changeFold = (column: KanbanColumn, folded: boolean) => {
    const { id: columnId } = column;
    if (column.tasks.length === 0 && firstNonempty >= 0) {
      setExpandedEmpty((prior) => {
        const next = new Set(prior);
        if (folded) next.add(columnId);
        else next.delete(columnId);
        return next;
      });
    } else if (isFoldable(columnId)) {
      const next = { ...preference, [columnId]: !folded };
      setManuallyFoldedBoard(folded ? undefined : foldContext);
      onFolds?.(next);
      setUnfoldedForAnchor((current) => ({ ...current, [columnId]: false }));
    }
    requestAnimationFrame(() => {
      const node = scrollerRef.current;
      const section =
        node &&
        lanesIn(node).find((entry) => entry.dataset.kanbanColumn === column.id);
      section
        ?.querySelector("header button, h2 button")
        ?.closest<HTMLButtonElement>("button")
        ?.focus({ preventScroll: true });
    });
  };

  const onScroll = (event: UIEvent<HTMLDivElement>) => {
    const scroller = event.currentTarget;
    if (!selectedId) closedScroll.current = scroller.scrollLeft;
    showScrollEdges(scroller);
  };

  const navigate = (event: KeyboardEvent<HTMLDivElement>) => {
    const node = scrollerRef.current;
    const from = event.target;
    if (
      !node ||
      drag.active ||
      !(from instanceof HTMLButtonElement) ||
      !from.matches("[data-kanban-card-open]")
    )
      return;
    const lanes = lanesIn(node);
    const lane = from.closest<HTMLElement>("[data-kanban-column]");
    const buttons = cardButtons(lane ?? undefined);
    const index = buttons.indexOf(from);
    let next: HTMLButtonElement | undefined;
    if (event.key === "ArrowUp" || event.key === "ArrowDown") {
      next = buttons[index + (event.key === "ArrowUp" ? -1 : 1)];
    } else if (
      lane &&
      (event.key === "ArrowLeft" || event.key === "ArrowRight")
    ) {
      const delta =
        (event.key === "ArrowLeft") === isRightToLeft(node) ? 1 : -1;
      for (
        let at = lanes.indexOf(lane) + delta;
        at >= 0 && at < lanes.length;
        at += delta
      ) {
        const neighbors = cardButtons(lanes[at]);
        if (neighbors.length) {
          next = neighbors[Math.min(index, neighbors.length - 1)];
          break;
        }
      }
    } else {
      return;
    }
    event.preventDefault();
    if (next) {
      next.focus({ preventScroll: true });
      revealCard(node, next);
    }
  };

  const shown = columns.filter((column) => !isFolded(column));
  const fallback = shown.find((column) => column.tasks.length > 0)?.tasks[0]
    ?.key;
  const focusId = shown.some((column) =>
    column.tasks.some((task) => task.key === focusKey),
  )
    ? focusKey
    : fallback;
  const trackGaps = Math.max(0, columns.length - 1) * columnGap;
  const rails = columns.length - shown.length;
  const openWidth = Math.max(
    columnWidth,
    status
      ? Math.min(
          maxColumnWidth,
          (size.sheet - trackGaps - rails * railWidth) /
            Math.max(shown.length, 1),
        )
      : (size.sheet - (statusColumnCount - 1) * columnGap) / statusColumnCount,
  );
  const tracks = columns.map((column) =>
    isFolded(column) ? railWidth : openWidth,
  );
  const fit = fitLanes(tracks, size.width, selectedIndex);
  const fitStart = fit?.first;
  const fitWidth = fit?.span;
  const gridStyle = {
    "--kanban-tracks": tracks.map((track) => `${String(track)}px`).join(" "),
    "--kanban-track-width": `${String(tracks.reduce((sum, track) => sum + track, 0) + trackGaps)}px`,
  } as CSSProperties;
  const dragVersion = columns
    .flatMap((column) => column.tasks)
    .find((task) => task.key === drag.taskKey)?.version;

  const previewsDrag = Boolean(preview);
  useLayoutEffect(() => {
    const node = scrollerRef.current;
    if (!node || !size.width) return;
    const lanes = lanesIn(node);
    const key = `${groupBy}-${initialFolded ? "folded" : "open"}`;
    const first = lanes[firstNonempty];
    if (positioned.current !== key) {
      positioned.current = key;
      closedScroll.current = first ? laneStart(node, first) : 0;
      if (!previewsDrag) node.scrollLeft = closedScroll.current;
      setFocusKey(undefined);
    }
    if (selectedId && fitStart !== undefined && lanes[fitStart]) {
      openScroll.current = true;
      node.scrollLeft = laneStart(node, lanes[fitStart]);
      const card = node.querySelector<HTMLButtonElement>(
        `[data-task-anchor="${CSS.escape(selectedId)}"]`,
      );
      if (card) revealCard(node, card);
    } else if (openScroll.current && !selectedId) {
      openScroll.current = false;
      node.scrollLeft = closedScroll.current;
    }
    showScrollEdges(node);
  }, [
    fitStart,
    fitWidth,
    firstNonempty,
    groupBy,
    previewsDrag,
    initialFolded,
    selectedId,
    size,
  ]);

  return (
    <section
      className={css.board}
      aria-label={t("web.taskBoard.board.label")}
      style={fitWidth === undefined ? undefined : { inlineSize: fitWidth }}
      data-panel-open={fit ? "" : undefined}
    >
      <VisuallyHidden aria-live="polite" aria-atomic="true">
        {drag.blocked && (
          <span key={drag.blocked.taskKey}>{drag.blocked.message}</span>
        )}
      </VisuallyHidden>
      <div className={css.surface}>
        <div
          {...drag.scrollProps}
          onPointerDownCapture={(event) => {
            const card =
              event.target instanceof Element
                ? event.target.closest<HTMLElement>("[data-kanban-draggable]")
                : undefined;
            const key = card?.dataset.kanbanDragKey;
            const version = key ? reviewTask(key)?.version : undefined;
            dragBinding.current =
              key && version !== undefined ? { key, version } : undefined;
          }}
          ref={setScroller}
          className={css.scroller}
          onKeyDown={navigate}
          onScroll={onScroll}
        >
          <div className={css.tracks} style={gridStyle}>
            {columns.map((column, index) => {
              const folded = isFolded(column);
              return (
                <Lane
                  key={groupBy + column.id}
                  column={column}
                  id={`${id}-${String(index)}`}
                  groupBy={groupBy}
                  currentReader={currentReader}
                  currentReaderId={currentReaderId}
                  folded={folded}
                  selectedId={selectedId}
                  anchorTaskKey={
                    column.id === anchorColumnId ? anchorTaskKey : undefined
                  }
                  unseen={unseen}
                  settledId={settledId}
                  focusId={focusId}
                  drag={drag}
                  dragVersion={dragVersion}
                  canReview={canReview}
                  onFocusCard={setFocusKey}
                  onOpen={onOpen}
                  onDecision={onDecision}
                  onFold={
                    canFold(column) && !drag.active
                      ? () => {
                          changeFold(column, folded);
                        }
                      : undefined
                  }
                />
              );
            })}
          </div>
          {canceledCount > 0 && (
            <div className={css.canceled}>
              <button
                className={css.more}
                type="button"
                onClick={onShowCanceled}
              >
                <bdi>
                  {t("web.tasks.list.canceledCount", { count: canceledCount })}
                </bdi>
                <Icon icon={ChevronRight} />
              </button>
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
