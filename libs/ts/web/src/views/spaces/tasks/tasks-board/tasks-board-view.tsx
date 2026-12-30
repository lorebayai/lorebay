"use client";

import { useTranslations } from "#translator";
import { Badge } from "@lorebay/ui/badge";
import { useFormats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import type { Translate } from "@lorebay/ui/messages";
import type { ReviewMove } from "@lorebay/ui/review-drag";
import type { DragPreview } from "@lorebay/ui/review-drag";
import {
  SegmentedControl,
  SegmentedControlIndicator,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { Face } from "@lorebay/ui/space-list";
import { Tooltip, TooltipContent, TooltipTrigger } from "@lorebay/ui/tooltip";
import { ChevronDown, ChevronRight, CircleX } from "lucide-react";
import { useState, type ReactNode } from "react";
import { isReleased } from "../../../../capabilities";
import {
  sceneRouteHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import {
  isWaitingOnReader,
  parseBlockerText,
  spokenAgent,
  TaskAgent,
  taskFirstName,
  taskMarkVisual,
  waitDurationOverDay,
} from "../tasks-list/task-appearance";
import {
  sortTasksInDisplayGroup,
  taskActorKey,
  taskDisplayGroup,
  type Task,
  type TaskDisplayGroup,
  type TaskDisplaySort,
} from "../tasks-list/tasks-list-model";
import css from "./tasks-board-view.module.css";

export type GroupBy = "status" | "agent" | "goal";
export type FoldPreference = Partial<Record<"planned" | "done", boolean>>;

export interface TasksBoardViewProps extends SceneNavigation {
  phone: boolean;
  tasks: readonly Task[];
  spaceTasks?: readonly Task[];
  agentNames?: readonly string[];
  goals?: Readonly<Record<string, unknown>>;
  groupBy?: GroupBy;
  sort?: TaskDisplaySort;
  showGoal?: boolean;
  showDone?: boolean;
  displayCounts?: Readonly<Partial<Record<TaskDisplayGroup, number>>>;
  hasFailed?: boolean;
  served?: boolean;
  selected?: string;
  unseen?: ReadonlySet<string>;
  currentReader: string;
  currentReaderId?: string;
  dragEnabled?: boolean;
  preview?: DragPreview;
  initiallyFolded?: boolean;
  folds?: FoldPreference;
  settled?: string;
  record?: ReactNode;
  onOpen: (id: string) => void;
  onFolds?: (folds: FoldPreference) => void;
  onCanceled?: () => void;
  onDecision?: (id: string, move: ReviewMove, version: number) => void;
  groupFooter?: Partial<Record<TaskDisplayGroup, ReactNode>>;
}

function shortCardWord(
  t: Translate,
  task: Task,
  readerId?: string,
): { text: string; tone: "attention" | "danger" | "quiet" } | undefined {
  const { visual } = taskMarkVisual(task, readerId);
  switch (visual) {
    case "question":
      return { text: t("web.tasks.rowWords.shortQuestion"), tone: "attention" };
    case "approval":
      return { text: t("web.tasks.rowWords.shortApproval"), tone: "attention" };
    case "result":
      return { text: t("web.tasks.rowWords.shortResult"), tone: "attention" };
    case "failed":
      return { text: t("web.tasks.rowWords.failed"), tone: "danger" };
    case "quiet":
      return { text: t("web.tasks.rowWords.shortQuiet"), tone: "quiet" };
    case "blocked":
      return {
        text: t("web.tasks.rowWords.shortBlocked"),
        tone: parseBlockerText(task.blocker)?.failed ? "danger" : "quiet",
      };
    case "returned":
      return { text: t("web.tasks.rowWords.returned"), tone: "quiet" };
    case "canceled":
      return {
        text: t("web.tasks.appearance.status", { state: "canceled" }),
        tone: "quiet",
      };
    case "waiting_other": {
      const recipient = task.waiter && taskFirstName(task.waiter);
      return {
        text: recipient
          ? t("web.tasks.rowWords.waitingOn", {
              name: `\u2068${recipient}\u2069`,
            })
          : t("web.tasks.appearance.waitingSomeone"),
        tone: "quiet",
      };
    }
    default:
      return undefined;
  }
}

function BoardCard({
  task,
  href,
  readerId,
  showGoal,
  onOpen,
}: {
  task: Task;
  href?: string;
  readerId?: string;
  showGoal?: boolean;
  onOpen: (key: string) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const word = shortCardWord(t, task, readerId);
  const waitAge = waitDurationOverDay(task, format);
  const actorLabel = spokenAgent(t, task);
  const isAgent = Boolean(task.agentInfo);
  const avatar = isAgent ? (
    <Tooltip>
      <TooltipTrigger
        render={<span className={css.avatar} aria-label={actorLabel} />}
      >
        <TaskAgent name={task.agent} {...task.agentInfo} />
      </TooltipTrigger>
      <TooltipContent>{actorLabel}</TooltipContent>
    </Tooltip>
  ) : (
    <span className={css.avatar} aria-label={task.sponsor}>
      <Face name={task.sponsor || task.agent} size="sm" />
    </span>
  );

  const inner = (
    <>
      <span className={css.cardTitle} dir="auto">
        {task.title}
      </span>
      {showGoal && task.goalLabel && (
        <span className={css.cardGoal} dir="auto">
          {task.goalLabel}
        </span>
      )}
      <span className={css.cardFoot}>
        {avatar}
        {word && (
          <span className={css.cardStatus} data-tone={word.tone}>
            {word.tone === "danger" ? (
              <CircleX size={14} strokeWidth={1.75} aria-hidden="true" />
            ) : (
              <span
                className={css.statusDot}
                data-tone={word.tone}
                aria-hidden="true"
              />
            )}
            <span className={css.statusWord}>{word.text}</span>
          </span>
        )}
        {waitAge && <span className={css.cardAge}>{waitAge}</span>}
      </span>
    </>
  );

  if (href) {
    return (
      <a
        href={href}
        className={css.card}
        data-board-card={task.key}
        onClick={(event) => {
          if (
            event.defaultPrevented ||
            event.button !== 0 ||
            event.metaKey ||
            event.ctrlKey ||
            event.shiftKey ||
            event.altKey
          ) {
            return;
          }
          event.preventDefault();
          onOpen(task.key);
        }}
      >
        {inner}
      </a>
    );
  }
  return (
    <button
      type="button"
      className={css.card}
      data-board-card={task.key}
      onClick={() => {
        onOpen(task.key);
      }}
    >
      {inner}
    </button>
  );
}

const desktopColumns = [
  "waiting_on_you",
  "needs_a_look",
  "working",
  "planned",
] as const;

export function TasksBoardView(props: TasksBoardViewProps) {
  const t = useTranslations();
  const format = useFormats();
  const {
    phone,
    spaceId,
    navigation,
    groupBy = "status",
    sort = "longest_wait",
    showGoal = false,
    showDone = false,
    displayCounts,
    hasFailed: serverHasFailed,
    served = false,
    currentReaderId,
    onOpen,
    groupFooter,
  } = props;
  const [phoneTab, setPhoneTab] = useState<
    "waiting_on_you" | "needs_a_look" | "working"
  >("waiting_on_you");
  const [plannedOpen, setPlannedOpen] = useState(false);
  const [doneOpen, setDoneOpen] = useState(false);

  if (!isReleased("board", navigation.released)) return null;

  const tasks = props.tasks.filter(
    (task) => task.id && task.spaceId === spaceId,
  );
  const byDisplay: Record<TaskDisplayGroup, Task[]> = {
    waiting_on_you: [],
    needs_a_look: [],
    working: [],
    planned: [],
    done: [],
  };
  for (const task of tasks) {
    const bucket = served
      ? (task.displayGroup ?? taskDisplayGroup(task, currentReaderId))
      : taskDisplayGroup(task, currentReaderId);
    byDisplay[bucket].push(task);
  }
  if (!served || sort !== "longest_wait") {
    for (const key of Object.keys(byDisplay) as TaskDisplayGroup[]) {
      byDisplay[key] = sortTasksInDisplayGroup(
        byDisplay[key],
        key,
        sort,
        format.compare,
      );
    }
  }
  const hasFailed =
    served && serverHasFailed !== undefined
      ? serverHasFailed
      : byDisplay.needs_a_look.some(
          (task) =>
            task.status === "failed" ||
            parseBlockerText(task.blocker)?.failed === true,
        );
  const waitingTotal =
    displayCounts?.waiting_on_you ?? byDisplay.waiting_on_you.length;
  const waitingBadge =
    waitingTotal > 0
      ? format.number(waitingTotal, { useGrouping: false })
      : undefined;
  const plannedCount = displayCounts?.planned ?? byDisplay.planned.length;
  const doneCount = displayCounts?.done ?? byDisplay.done.length;
  const hasUnopened = byDisplay.done.some((task) => task.unopened);
  const hasPastDone = byDisplay.done.some((task) => task.pastDone);
  const visibleDoneCount = hasPastDone
    ? undefined
    : Math.max(doneCount, byDisplay.done.length);
  const showDoneLine =
    (showDone || hasUnopened) && (doneCount > 0 || byDisplay.done.length > 0);

  const columnTitle = (key: TaskDisplayGroup) => {
    switch (key) {
      case "waiting_on_you":
        return t("web.tasks.display.groupWaitingOnYou");
      case "needs_a_look":
        return t("web.tasks.display.groupNeedsALook");
      case "working":
        return t("web.tasks.display.groupWorking");
      case "planned":
        return t("web.tasks.display.groupPlanned");
      case "done":
        return t("web.tasks.display.groupDone");
    }
  };

  const renderCard = (task: Task) => (
    <BoardCard
      key={task.id}
      task={task}
      href={sceneRouteHref(props.webBase ?? "", props, "task", task.key)}
      readerId={currentReaderId}
      showGoal={showGoal && groupBy !== "goal"}
      onOpen={onOpen}
    />
  );

  if (phone) {
    const activeCards = byDisplay[phoneTab];
    return (
      <div className={css.phoneBoard} data-board="phone">
        <SegmentedControl
          className={css.phoneTabs}
          aria-label={t("web.taskBoard.board.label")}
          value={phoneTab}
          onValueChange={(value) => {
            if (
              value === "waiting_on_you" ||
              value === "needs_a_look" ||
              value === "working"
            ) {
              setPhoneTab(value);
            }
          }}
        >
          <SegmentedControlIndicator />
          <SegmentedControlItem
            value="waiting_on_you"
            className={css.phoneTabItem}
          >
            <span>{t("web.tasks.display.groupWaitingOnYou")}</span>
            {waitingBadge && (
              <span className={css.phoneTabCount}>{waitingBadge}</span>
            )}
          </SegmentedControlItem>
          <SegmentedControlItem
            value="needs_a_look"
            className={css.phoneTabItem}
          >
            <span>{t("web.tasks.display.groupNeedsALook")}</span>
            {hasFailed && <span className={css.failedDot} aria-hidden="true" />}
          </SegmentedControlItem>
          <SegmentedControlItem value="working" className={css.phoneTabItem}>
            {t("web.tasks.display.groupWorking")}
          </SegmentedControlItem>
        </SegmentedControl>

        <div className={css.phoneCards}>
          {activeCards.map(renderCard)}
          {groupFooter?.[phoneTab]}
        </div>

        {(plannedCount > 0 || groupFooter?.planned) && (
          <div className={css.closedSection}>
            <button
              type="button"
              className={css.closedRow}
              aria-expanded={plannedOpen}
              onClick={() => {
                setPlannedOpen((open) => !open);
              }}
            >
              <span>{t("web.tasks.display.groupPlanned")}</span>
              <span className={css.closedCount}>
                {format.number(plannedCount, {
                  useGrouping: false,
                })}
              </span>
              <Icon
                icon={plannedOpen ? ChevronDown : ChevronRight}
                className={css.closedChevron}
              />
            </button>
            {plannedOpen && (
              <div className={css.phoneCards}>
                {byDisplay.planned.map(renderCard)}
                {groupFooter?.planned}
              </div>
            )}
          </div>
        )}

        {showDoneLine && (
          <div className={css.closedSection}>
            <button
              type="button"
              className={css.closedRow}
              aria-expanded={doneOpen}
              onClick={() => {
                setDoneOpen((open) => !open);
              }}
            >
              <span>{t("web.tasks.display.groupDone")}</span>
              {visibleDoneCount !== undefined && (
                <span className={css.closedCount}>
                  {format.number(visibleDoneCount, { useGrouping: false })}
                </span>
              )}
              <Icon
                icon={doneOpen ? ChevronDown : ChevronRight}
                className={css.closedChevron}
              />
            </button>
            {doneOpen && (
              <div className={css.phoneCards}>
                {byDisplay.done.map(renderCard)}
                {groupFooter?.done}
              </div>
            )}
          </div>
        )}
      </div>
    );
  }

  const doneSection = showDoneLine && (
    <div className={css.desktopDone}>
      <button
        type="button"
        className={css.closedRow}
        aria-expanded={doneOpen}
        onClick={() => {
          setDoneOpen((open) => !open);
        }}
      >
        <span>{t("web.tasks.display.groupDone")}</span>
        {visibleDoneCount !== undefined && (
          <span className={css.closedCount}>
            {format.number(visibleDoneCount, { useGrouping: false })}
          </span>
        )}
        <Icon
          icon={ChevronDown}
          className={css.closedChevron}
          data-open={doneOpen || undefined}
        />
      </button>
      {doneOpen && (
        <div className={css.doneGrid}>
          {byDisplay.done.map(renderCard)}
          {groupFooter?.done}
        </div>
      )}
    </div>
  );

  if (groupBy === "goal" || groupBy === "agent") {
    const activeTasks = [
      ...byDisplay.waiting_on_you,
      ...byDisplay.needs_a_look,
      ...byDisplay.working,
      ...byDisplay.planned,
    ];
    const groups = new Map<string, { label: string; items: Task[] }>();
    for (const task of activeTasks) {
      const id =
        groupBy === "goal" ? (task.goalId ?? "unfiled") : taskActorKey(task);
      const label =
        groupBy === "goal"
          ? (task.goalLabel ?? t("web.tasks.list.unfiled"))
          : task.agent;
      const entry = groups.get(id) ?? { label, items: [] };
      entry.items.push(task);
      groups.set(id, entry);
    }
    const orderedGroups = [...groups.entries()].sort((a, b) => {
      if (a[0] === "unfiled") return 1;
      if (b[0] === "unfiled") return -1;
      return format.compare(a[1].label, b[1].label);
    });
    const activeFooters = (
      ["waiting_on_you", "needs_a_look", "working", "planned"] as const
    )
      .map((key) => ({ key, node: groupFooter?.[key] }))
      .filter((entry) => entry.node !== undefined);
    return (
      <div className={css.boardWrap} data-board="desktop">
        <div
          className={css.columns}
          role="region"
          aria-label={t("web.taskBoard.board.label")}
        >
          {orderedGroups.map(([id, group]) => {
            const waitingInGroup = group.items.filter((task) =>
              served
                ? task.displayGroup === "waiting_on_you"
                : isWaitingOnReader(task, undefined, currentReaderId),
            ).length;
            return (
              <section key={id} className={css.column}>
                <h2 className={css.columnHeading}>
                  <span className={css.columnTitle}>{group.label}</span>
                  {waitingInGroup > 0 && (
                    <Badge variant="count" size="sm">
                      {String(waitingInGroup)}
                    </Badge>
                  )}
                </h2>
                <div className={css.columnCards}>
                  {group.items.map(renderCard)}
                </div>
              </section>
            );
          })}
        </div>
        {activeFooters.map(({ key, node }) => (
          <div key={key}>{node}</div>
        ))}
        {doneSection}
      </div>
    );
  }

  return (
    <div className={css.boardWrap} data-board="desktop">
      <div
        className={css.columns}
        role="region"
        aria-label={t("web.taskBoard.board.label")}
      >
        {desktopColumns.map((key) => (
          <section key={key} className={css.column} data-column={key}>
            <h2 className={css.columnHeading}>
              <span className={css.columnTitle}>{columnTitle(key)}</span>
              {key === "waiting_on_you" && waitingBadge && (
                <Badge variant="count" size="sm">
                  {waitingBadge}
                </Badge>
              )}
            </h2>
            <div className={css.columnCards}>
              {byDisplay[key].map(renderCard)}
              {groupFooter?.[key]}
            </div>
          </section>
        ))}
      </div>

      {doneSection}
    </div>
  );
}
