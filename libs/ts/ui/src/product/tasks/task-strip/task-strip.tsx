import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { CSSProperties, ReactNode } from "react";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Card } from "../../../primitives/card";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "../../files/file-thumbnail";
import { ObjectRef } from "../../shared/object-ref";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import styles from "./task-strip.module.css";

type TaskState = StatusState<"task">;

type TaskOutput = {
  name: string;
  preview: FileThumbnailPreview;
  reviewState?: StatusState<"review">;
};

type TaskRequest = {
  who: string;
  viewer?: string;
  question: string;
  age?: string;
};

export type TaskStripTask = {
  taskKey: string;
  title: string;
  state: TaskState;
  now?: string;
  age?: string;
  who?: string;
  viewer?: string;
  since?: string;
  href?: string;
  output?: TaskOutput;
  request?: TaskRequest;
  waitingTab?: ReactNode;
};

export type TaskStripProps = Omit<PartProps<"li">, "children"> & {
  task: TaskStripTask;
  variant?: "word" | "column";
};

function TaskTitle({ task }: { task: TaskStripTask }) {
  return (
    <p className={styles.title}>
      {task.href ? (
        <ObjectRef
          variant="key"
          href={task.href}
          title={task.title}
          objectKey={task.taskKey}
        />
      ) : (
        <>
          <span className={styles.taskKey}>{task.taskKey}</span>{" "}
          <bdi>{task.title}</bdi>
        </>
      )}
    </p>
  );
}

function TaskStatus({ task }: { task: TaskStripTask }) {
  return (
    <StatusLabel
      className={styles.state}
      object="task"
      state={task.state}
      who={task.who}
      viewer={task.viewer}
      since={task.since}
    />
  );
}

function Thumbnail({ output }: { output: TaskOutput }) {
  return (
    <FileThumbnail
      className={styles.thumbnail}
      size="xs"
      preview={output.preview}
    />
  );
}

function Output({ output, review }: { output: TaskOutput; review?: boolean }) {
  return (
    <>
      <Thumbnail output={output} />
      <span className={styles.fileName}>
        <bdi>{output.name}</bdi>
      </span>
      {review && output.reviewState && (
        <StatusLabel object="review" state={output.reviewState} />
      )}
    </>
  );
}

function WaitingRequest({ request }: { request: TaskRequest }) {
  return (
    <div className={styles.request}>
      <StatusLabel
        object="request"
        state="waiting"
        who={request.who}
        viewer={request.viewer}
      />
      <span className={styles.question}>{request.question}</span>
      {request.age && <span className={styles.age}>{request.age}</span>}
    </div>
  );
}

function WordRow({ task }: { task: TaskStripTask }) {
  return (
    <>
      <TaskStatus task={task} />
      <TaskTitle task={task} />
      {task.age && <span className={styles.age}>{task.age}</span>}
      {task.now && <p className={styles.now}>{task.now}</p>}
      {task.request && <WaitingRequest request={task.request} />}
      {task.output && (
        <div className={styles.output}>
          <Output output={task.output} review />
        </div>
      )}
    </>
  );
}

function ColumnCard({ task }: { task: TaskStripTask }) {
  return (
    <>
      {task.waitingTab && (
        <div className={styles.waitingTab}>{task.waitingTab}</div>
      )}
      <Card size="tight" className={styles.columnCard}>
        <TaskTitle task={task} />
        {task.now && <p className={styles.now}>{task.now}</p>}
        <div className={styles.cardFooter}>
          {task.output && <Output output={task.output} />}
          {task.age && <span className={styles.age}>{task.age}</span>}
        </div>
      </Card>
    </>
  );
}

export function TaskStrip({
  task,
  variant = "word",
  className,
  render,
  ...props
}: TaskStripProps) {
  return renderElement(
    "li",
    mergeProps(
      {
        className: partClassName(styles.strip, className),
        "data-variant": variant,
        "data-state": task.state,
        children:
          variant === "word" ? (
            <WordRow task={task} />
          ) : (
            <ColumnCard task={task} />
          ),
      },
      props,
    ),
    render,
  );
}

export type TaskStripListProps = PartProps<"ul">;

export function TaskStripList({
  className,
  render,
  ...props
}: TaskStripListProps) {
  return renderElement(
    "ul",
    mergeProps(
      { className: partClassName(styles.list, className), role: "list" },
      props,
    ),
    render,
  );
}

export type TaskTimelineItem = {
  task: TaskStripTask;
  /** Fractional day offsets from the start of the visible timeline. */
  start: number;
  end: number;
  figureAge?: string;
  waitingFace?: ReactNode;
};

export type TaskTimelineProps = Omit<PartProps<"div">, "children"> & {
  days: readonly string[];
  /** Fractional day offset from the start of the visible timeline. */
  today: number;
  items: readonly TaskTimelineItem[];
  label: string;
  legend?: boolean;
};

const legendItems = [
  { state: "working", label: "ui.tasks.strip.running" },
  { state: "planned", label: "ui.tasks.strip.planned" },
  { state: "waiting", label: "ui.tasks.strip.waiting" },
] as const;

function percentage(days: readonly string[], offset: number) {
  return `${String(days.length ? (offset / days.length) * 100 : 0)}%`;
}

function TimelineRow({
  item,
  days,
}: {
  item: TaskTimelineItem;
  days: readonly string[];
}) {
  const t = useTranslations();
  const { task, start, end } = item;
  const age = item.figureAge ?? task.age;
  const firstDay = days[Math.max(0, Math.floor(start))];
  const lastDay =
    days[
      Math.min(days.length - 1, Math.max(Math.floor(start), Math.ceil(end) - 1))
    ];
  const initials = Array.from(task.who?.trim() ?? "")[0];
  const bounds: CSSProperties = {
    insetInlineStart: percentage(days, start),
    inlineSize: percentage(days, end - start),
  };

  return (
    <li className={styles.figureRow}>
      <TaskTitle task={task} />
      {firstDay && lastDay && (
        <VisuallyHidden>
          {firstDay === lastDay
            ? firstDay
            : t("ui.tasks.strip.dateRange", { firstDay, lastDay })}
        </VisuallyHidden>
      )}
      <div className={styles.track}>
        <div className={styles.bar} data-state={task.state} style={bounds}>
          {task.state === "waiting" &&
            (item.waitingFace ??
              (initials && (
                <Avatar
                  size="xs"
                  variant="pale"
                  className={styles.waitingFace}
                  aria-hidden="true"
                >
                  <AvatarFallback>{initials}</AvatarFallback>
                </Avatar>
              )))}
          {task.state === "done" && task.output && (
            <Thumbnail output={task.output} />
          )}
        </div>
      </div>
      <div className={styles.figureStatus}>
        <TaskStatus task={task} />
        {age && <span className={styles.age}>{age}</span>}
      </div>
    </li>
  );
}

function TimelineContent({
  days,
  today,
  items,
  label,
  legend,
}: Pick<TaskTimelineProps, "days" | "today" | "items" | "label" | "legend">) {
  const t = useTranslations();
  const position = { "--task-today": percentage(days, today) } as CSSProperties;

  return (
    <>
      <div
        className={styles.timeline}
        role="region"
        aria-label={label}
        tabIndex={0}
      >
        <div className={styles.timelineInner} style={position}>
          <div className={styles.axis}>
            <div className={styles.track}>
              {days.map((day, index) => (
                <span
                  key={day}
                  style={{ insetInlineStart: percentage(days, index) }}
                >
                  {day}
                </span>
              ))}
              <strong>{t("ui.tasks.strip.today")}</strong>
            </div>
          </div>
          <ul className={styles.figureList} role="list">
            {items.map((item) => (
              <TimelineRow key={item.task.taskKey} item={item} days={days} />
            ))}
          </ul>
        </div>
      </div>
      <TaskStripList className={styles.timelineWords} aria-label={label}>
        {items.map(({ task }) => (
          <TaskStrip key={task.taskKey} task={task} />
        ))}
      </TaskStripList>
      {legend && (
        <p className={styles.legend}>
          {legendItems.map(({ state, label }) => (
            <span key={state}>
              <span
                className={styles.legendMark}
                data-state={state}
                aria-hidden="true"
              />
              {t(label)}
            </span>
          ))}
        </p>
      )}
    </>
  );
}

export function TaskTimeline({
  days,
  today,
  items,
  label,
  legend = false,
  className,
  render,
  ...props
}: TaskTimelineProps) {
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.timelineRoot, className),
        children: (
          <TimelineContent
            days={days}
            today={today}
            items={items}
            label={label}
            legend={legend}
          />
        ),
      },
      props,
    ),
    render,
  );
}

export type TaskStatusColumn = {
  state: TaskState;
  tasks: readonly TaskStripTask[];
};

export type TaskStatusBoardProps = Omit<PartProps<"div">, "children"> & {
  label: string;
  columns: readonly TaskStatusColumn[];
};

export function TaskStatusBoard({
  columns,
  label,
  className,
  render,
  ...props
}: TaskStatusBoardProps) {
  const format = useFormats();
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.columns, className),
        role: "region",
        "aria-label": label,
        tabIndex: 0,
        children: columns.map(({ state, tasks }) => (
          <section className={styles.column} key={state}>
            <h2 className={styles.columnHeader}>
              <StatusLabel
                className={styles.columnStatus}
                object="task"
                state={state}
              />
              <span className={styles.columnCount}>
                {format.number(tasks.length)}
              </span>
            </h2>
            <ul className={styles.cards} role="list">
              {tasks.map((task) => (
                <TaskStrip key={task.taskKey} task={task} variant="column" />
              ))}
            </ul>
          </section>
        )),
      },
      props,
    ),
    render,
  );
}
