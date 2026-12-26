import { useTranslations } from "#translator";
import { CircleDashed } from "lucide-react";
import { Fragment, type ReactNode } from "react";
import type { Translate } from "../../../messages";
import { Icon } from "../../icon";
import { Figure, type FigureProps } from "../figure";
import {
  TreeLevels,
  type MapGraphFooterItem,
  type MapGraphNode,
} from "./map-graph-tree";
import styles from "./map-graph.module.css";

export interface MapGraphCheck {
  id: string;
  label: string;
  detail?: string | readonly string[];
  mark?: ReactNode;
}

export type MapGraphTask = {
  id: string;
  title: string;
  keyLabel?: string;
  detail?: string | readonly string[];
  /** Plain-language state used in the table and as fallback text for the status slot. */
  state?: string;
  mark?: ReactNode;
  /** A missing or unknown check ID places the task under “Not tied to a check”. */
  checkId?: string;
} & ({ status?: null } | { state: string; status?: ReactNode });

export interface MapGraphLabels {
  /** Heads the tasks whose check is missing or unknown. */
  loose: string;
  noChecks: string;
  more: (count: number) => string;
  fewer: string;
  caption: string;
  columns: { check: string; state: string; tasks: string };
  noTasks: string;
  treeCaption: string;
  treeColumns: { name: string; detail: string; links: string };
}

export function mapGraphLabels(t: Translate): MapGraphLabels {
  return {
    loose: t("ui.goalCharts.mapGraph.loose"),
    noChecks: t("ui.goalCharts.mapGraph.noChecks"),
    more: (count) => t("ui.goalCharts.mapGraph.more", { count }),
    fewer: t("ui.goalCharts.mapGraph.fewer"),
    caption: t("ui.goalCharts.mapGraph.caption"),
    columns: {
      check: t("ui.goalCharts.mapGraph.checkColumn"),
      state: t("ui.goalCharts.mapGraph.stateColumn"),
      tasks: t("ui.goalCharts.mapGraph.tasksColumn"),
    },
    noTasks: t("ui.goalCharts.mapGraph.noTasks"),
    treeCaption: t("ui.goalCharts.mapGraph.treeCaption"),
    treeColumns: {
      name: t("ui.goalCharts.mapGraph.nameColumn"),
      detail: t("ui.goalCharts.mapGraph.detailColumn"),
      links: t("ui.goalCharts.mapGraph.linksColumn"),
    },
  };
}

type MapGraphFigureProps = Omit<
  FigureProps,
  "children" | "legend" | "table"
> & {
  root: ReactNode;
  variant?: "graph" | "outline";
  labels?: Partial<MapGraphLabels>;
};

export type MapGraphProps = MapGraphFigureProps &
  (
    | {
        levels?: "checks";
        checks: readonly MapGraphCheck[];
        tasks: readonly MapGraphTask[];
        /** Maximum tasks visible under each check before disclosure. Defaults to three. */
        limit?: number;
      }
    | {
        levels: "tree";
        nodes: readonly MapGraphNode[];
        footer?: { label: string; items: readonly MapGraphFooterItem[] };
      }
  );

function NodeDetail({
  detail,
}: {
  detail: NonNullable<MapGraphTask["detail"]>;
}) {
  if (typeof detail === "string") return <small>{detail}</small>;
  return (
    <small className={styles.detail}>
      <span>
        {detail.map((item, index) => (
          <Fragment key={`${String(index)}-${item}`}>
            {index > 0 && " "}
            <span>{item}</span>
          </Fragment>
        ))}
      </span>
    </small>
  );
}

function TaskNode({ task }: { task: MapGraphTask }) {
  return (
    <li className={styles.task}>
      <div className={styles.node}>
        {task.mark != null && (
          <span className={styles.taskMark}>{task.mark}</span>
        )}
        <span className={styles.text}>
          <strong>
            {task.keyLabel && (
              <span className={styles.key}>{task.keyLabel} </span>
            )}
            {task.title}
          </strong>
          {task.detail && <NodeDetail detail={task.detail} />}
        </span>
        {(task.status ?? task.state) && (
          <span className={styles.taskStatus}>{task.status ?? task.state}</span>
        )}
      </div>
    </li>
  );
}

function TaskList({
  tasks,
  limit,
  labels,
}: {
  tasks: readonly MapGraphTask[];
  limit: number;
  labels: MapGraphLabels;
}) {
  const extra = tasks.slice(limit);

  return (
    <ul className={styles.tasks} role="list">
      {tasks.slice(0, limit).map((task) => (
        <TaskNode key={task.id} task={task} />
      ))}
      {extra.length > 0 && (
        <li className={styles.more}>
          <details>
            <summary>
              <span className={styles.showMore}>
                {labels.more(extra.length)}
              </span>
              <span className={styles.showFewer}>{labels.fewer}</span>
            </summary>
            <ul className={styles.extraTasks} role="list">
              {extra.map((task) => (
                <TaskNode key={task.id} task={task} />
              ))}
            </ul>
          </details>
        </li>
      )}
    </ul>
  );
}

function CheckNode({
  check,
  tasks,
  limit,
  labels,
  muted,
}: {
  check: MapGraphCheck;
  tasks: readonly MapGraphTask[];
  limit: number;
  labels: MapGraphLabels;
  muted?: boolean;
}) {
  return (
    <li className={styles.check} data-branch={tasks.length > 0 || undefined}>
      <div className={styles.node} data-muted={muted || undefined}>
        {check.mark != null && (
          <span className={styles.checkMark}>{check.mark}</span>
        )}
        <span className={styles.text}>
          <strong>{check.label}</strong>
          {check.detail && <NodeDetail detail={check.detail} />}
        </span>
      </div>
      {tasks.length > 0 && (
        <TaskList tasks={tasks} limit={limit} labels={labels} />
      )}
    </li>
  );
}

function CheckLevels({
  levels,
  root,
  checks,
  tasks,
  variant = "graph",
  limit = 3,
  labels,
  ...figure
}: Extract<MapGraphProps, { levels?: "checks" }>) {
  const t = useTranslations();
  const text = { ...mapGraphLabels(t), ...labels };
  const branches = checks.map((check) => ({
    id: `check-${check.id}`,
    check,
    tasks: [] as MapGraphTask[],
    muted: false,
  }));
  const byCheck = new Map(
    branches.map((branch) => [branch.check.id, branch.tasks]),
  );
  const loose: MapGraphTask[] = [];
  for (const task of tasks) {
    const group =
      task.checkId === undefined ? undefined : byCheck.get(task.checkId);
    (group ?? loose).push(task);
  }
  if (loose.length > 0) {
    branches.push({
      id: "loose",
      check: {
        id: "loose",
        label: text.loose,
        mark: <Icon icon={CircleDashed} />,
      },
      tasks: loose,
      muted: true,
    });
  }

  const formatTask = ({ keyLabel, title, state }: MapGraphTask) => {
    const task = [keyLabel, title].filter(Boolean).join(" ");
    return state
      ? t("ui.goalCharts.mapGraph.taskWithState", { task, state })
      : task;
  };
  const table =
    variant === "graph" && branches.length > 0
      ? {
          caption: text.caption,
          columns: [
            { id: "check", label: text.columns.check },
            { id: "state", label: text.columns.state },
            { id: "tasks", label: text.columns.tasks },
          ],
          rows: branches.map(({ id, check, tasks }) => {
            const entries = tasks.map(formatTask);
            return {
              id,
              cells: {
                check: check.label,
                state:
                  typeof check.detail === "string"
                    ? check.detail
                    : check.detail?.join(" · "),
                tasks: entries.length
                  ? entries.reduce((first, second) =>
                      t("ui.goalCharts.mapGraph.taskJoin", { first, second }),
                    )
                  : text.noTasks,
              },
            };
          }),
        }
      : undefined;
  const taskLimit = Math.max(0, Math.trunc(limit));

  return (
    <Figure {...figure} table={table}>
      <div className={styles.map} data-variant={variant} data-levels={levels}>
        <div className={styles.layout}>
          <div className={styles.root}>{root}</div>
          <ul className={styles.checks} role="list">
            {checks.length === 0 && (
              <CheckNode
                check={{
                  id: "empty",
                  label: text.noChecks,
                  mark: <Icon icon={CircleDashed} />,
                }}
                tasks={[]}
                limit={taskLimit}
                labels={text}
                muted
              />
            )}
            {branches.map(({ id, check, tasks, muted }) => (
              <CheckNode
                key={id}
                check={check}
                tasks={tasks}
                limit={taskLimit}
                labels={text}
                muted={muted}
              />
            ))}
          </ul>
        </div>
      </div>
    </Figure>
  );
}

export function MapGraph(props: MapGraphProps) {
  return props.levels === "tree" ? (
    <TreeLevels {...props} />
  ) : (
    <CheckLevels {...props} />
  );
}
