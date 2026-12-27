"use client";

import { taskActorKey } from "../tasks-list/tasks-list-model";
import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { DragPreview, ReviewMove } from "@lorebay/ui/review-drag";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { isReleased } from "../../../../capabilities";
import { useContext, useRef, type ReactNode } from "react";
import {
  groupLabel,
  type Task,
  type TaskGroup,
} from "../tasks-list/tasks-list-model";
import { useBoardPlace } from "./board-place";
import {
  KanbanBoard,
  type FoldPreference,
  type GroupBy,
  type KanbanColumn,
} from "./kanban-board";
import { Shelves, type ShelfGoalRecord } from "./shelves";
import css from "./tasks-board-view.module.css";

const lanes: readonly {
  id: string;
  label: (t: Translate) => string;
  groups: readonly TaskGroup[];
}[] = [
  {
    id: "planned",
    label: (t) => groupLabel(t, "planned"),
    groups: ["planned"],
  },
  {
    id: "agents",
    label: (t) => t("web.taskBoard.board.laneAgents"),
    groups: ["failed", "returned", "working"],
  },
  {
    id: "waiting",
    label: (t) => groupLabel(t, "waiting"),
    groups: ["waiting"],
  },
  { id: "review", label: (t) => groupLabel(t, "review"), groups: ["review"] },
  { id: "done", label: (t) => groupLabel(t, "done"), groups: ["done"] },
];

function columns(
  t: Translate,
  tasks: readonly Task[],
  grouped: GroupBy,
  compare: (a: string, b: string) => number,
): KanbanColumn[] {
  const shown = tasks.filter(({ group }) => group !== "canceled");
  if (grouped !== "status") {
    const key = (task: Task) =>
      grouped === "agent" ? taskActorKey(task) : (task.goal ?? "unfiled");
    const names = new Map(
      shown.map((task) => [
        key(task),
        grouped === "agent"
          ? task.agent
          : (task.goalLabel ?? t("web.tasks.list.unfiled")),
      ]),
    );
    return [...names.entries()]
      .sort((first, second) => {
        if (first[0] === "unfiled") return 1;
        if (second[0] === "unfiled") return -1;
        return compare(first[1], second[1]);
      })
      .map(([id, label]) => ({
        id,
        label,
        agent: grouped === "agent" ? label : undefined,
        tasks: shown.filter((task) => key(task) === id),
      }));
  }
  return lanes.map(({ id, label, groups }) => ({
    id,
    label: label(t),
    tasks: groups.flatMap((group) =>
      shown.filter((task) => task.group === group),
    ),
  }));
}

export interface TasksBoardViewProps extends SceneNavigation {
  phone: boolean;
  tasks: readonly Task[];
  spaceTasks: readonly Task[];
  agentNames: readonly string[];
  goals?: Readonly<Record<string, ShelfGoalRecord>>;
  groupBy: GroupBy;
  selected?: string;
  unseen?: ReadonlySet<string>;
  currentReader: string;
  currentReaderId?: string;
  dragEnabled: boolean;
  preview?: DragPreview;
  initiallyFolded?: boolean;
  folds: FoldPreference;
  settled?: string;
  record?: ReactNode;
  onOpen: (id: string) => void;
  onFolds: (folds: FoldPreference) => void;
  onCanceled: () => void;
  onDecision: (id: string, move: ReviewMove, version: number) => void;
}

export function TasksBoardView(props: TasksBoardViewProps) {
  const frameBase = useContext(FrameWebBase);
  const base = props.webBase ?? frameBase;
  const { navigation, spaceId, selected } = props;
  if (
    !isReleased("board", navigation.released) ||
    !sceneRouteHref(base, props, "tasks")
  )
    return null;
  const scoped = (task: Task) => Boolean(task.id && task.spaceId === spaceId);
  const tasks = props.tasks.filter(scoped);
  const spaceTasks = props.spaceTasks.filter(scoped);
  const openable = (key: string) =>
    Boolean(sceneRouteHref(base, props, "task", key));
  const active =
    selected &&
    openable(selected) &&
    spaceTasks.some(({ key }) => key === selected)
      ? selected
      : undefined;
  const dragEnabled =
    props.dragEnabled && !!navigation.permissions?.has("write_content");
  const canReview = (task: Task) =>
    dragEnabled &&
    task.group === "review" &&
    Boolean(task.id && task.mayReview && task.version !== undefined) &&
    openable(task.key);
  const goals = Object.fromEntries(
    Object.entries(props.goals ?? {}).flatMap(([key, goal]) => {
      if (
        !goal.id ||
        goal.spaceId !== spaceId ||
        goal.key !== key ||
        !spaceTasks.some((task) => task.goalId === goal.id && task.goal === key)
      )
        return [];
      const href = allowedRouteHref(base, navigation, goal.href, "goal", {
        spaceId,
        params: { namespace: props.namespace, space: props.spaceSlug, key },
      });
      return href ? [[key, { ...goal, href }]] : [];
    }),
  );
  return (
    <ScopedTasksBoard
      key={sceneScopeKey(props)}
      {...props}
      tasks={tasks}
      spaceTasks={spaceTasks}
      selected={active}
      record={active ? props.record : undefined}
      dragEnabled={dragEnabled}
      canReview={canReview}
      goals={goals}
      onOpen={(id) => {
        if (openable(id) && spaceTasks.some(({ key }) => key === id))
          props.onOpen(id);
      }}
      onDecision={(id, move, version) => {
        if (
          tasks.some(
            (task) =>
              task.key === id &&
              canReview(task) &&
              task.version === version &&
              (move !== "accept" || task.mayAccept),
          )
        )
          props.onDecision(id, move, version);
      }}
    />
  );
}

function ScopedTasksBoard({
  phone,
  tasks,
  spaceTasks,
  agentNames,
  goals,
  groupBy,
  selected,
  unseen,
  currentReader,
  currentReaderId,
  dragEnabled,
  preview,
  initiallyFolded,
  folds,
  settled,
  record,
  onOpen,
  onFolds,
  onCanceled,
  onDecision,
  canReview,
}: TasksBoardViewProps & { canReview: (task: Task) => boolean }) {
  const t = useTranslations();
  const format = useFormats();
  const origin = useRef<HTMLElement>(null);
  const { kanban, shelves, layout, place } = useBoardPlace(
    tasks.length > 0,
    phone,
    selected,
    origin,
  );
  function open(id: string, trigger?: HTMLElement) {
    if (trigger) origin.current = trigger;
    onOpen(id);
  }
  return (
    <div className={css.tasks}>
      <div
        className={css.boardLayout}
        ref={layout}
        data-phone={phone || undefined}
        data-open={!!record || undefined}
      >
        <div className={css.kanban} data-task-form="kanban" ref={kanban}>
          {!phone && (
            <KanbanBoard
              columns={columns(t, tasks, groupBy, format.compare)}
              groupBy={groupBy}
              selectedId={selected}
              anchorTaskKey={place?.key}
              unseen={unseen}
              currentReader={currentReader}
              currentReaderId={currentReaderId}
              onOpen={open}
              onDecision={(id, move, version, trigger) => {
                if (trigger) origin.current = trigger;
                onDecision(id, move, version);
              }}
              onShowCanceled={onCanceled}
              canceledCount={
                tasks.filter(({ group }) => group === "canceled").length
              }
              dragEnabled={dragEnabled}
              preview={preview}
              initialFolded={initiallyFolded}
              folds={folds}
              onFolds={onFolds}
              settledId={settled}
              canReview={canReview}
            />
          )}
        </div>
        <div className={css.shelves} data-task-form="shelves" ref={shelves}>
          <Shelves
            tasks={[...tasks]}
            allTasks={[...spaceTasks]}
            agentNames={agentNames}
            goalRecords={goals}
            open={open}
            active={selected}
            phone={phone}
            groupBy={groupBy}
            currentReader={currentReader}
            currentReaderId={currentReaderId}
            unseen={unseen}
            anchorTaskKey={place?.key}
          />
        </div>
        {record && <div className={css.boardPane}>{record}</div>}
      </div>
    </div>
  );
}
