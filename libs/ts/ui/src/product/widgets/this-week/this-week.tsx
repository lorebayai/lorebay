import { useLocale, useTranslations } from "#translator";
import { Calendar } from "lucide-react";
import { formats } from "../../../format";
import {
  TimelineChart,
  TimelineChartDraft,
  calendarDay,
  relativeDue,
  type TimelineChartItem,
} from "../../../patterns/timeline-chart";
import {
  WidgetFrame,
  type WidgetFrameMenuProps,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { StatusLabel } from "../../shared/status-label";
import styles from "./this-week.module.css";

type ThisWeekHealth = "on" | "risk" | "off";

type Deadline = {
  id: string;
  title: string;
  space: { id: string; name: string };
  due: string;
};

/** Due dates are ISO calendar days. Request times use local 24-hour HH:mm. */
export type ThisWeekDeadline = Deadline &
  (
    | { kind: "goal"; health: ThisWeekHealth; owner?: string }
    | {
        kind: "request";
        time?: string;
        asker: string;
        recipient: { id: string; name: string };
      }
  );

export type ThisWeekProps = Omit<
  WidgetFrameProps,
  | "title"
  | "icon"
  | "children"
  | "footer"
  | "loadingPlaceholder"
  | "seeAll"
  | "menu"
> & {
  /** Open goal deadlines and waiting requests already authorized for this reader. */
  deadlines: readonly ThisWeekDeadline[];
  /** The current ISO calendar day in the reader's time zone. */
  today: string;
  viewerId?: string;
  /** Saved Space IDs for results, independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  menu?: Omit<WidgetFrameMenuProps, "order">;
  seeAll?:
    | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
    | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;
};

type ScheduledDeadline = { deadline: ThisWeekDeadline; day: number };

function deadlineTime({ deadline }: ScheduledDeadline) {
  return deadline.kind === "request" ? (deadline.time ?? "24:00") : "24:00";
}

const title = "This week";
const weekLength = 7;
const agendaLimits = { S: 3, M: 5, L: 8, phone: 3 } as const;
const emptyState = {
  kind: "empty",
  message: "No deadlines this week",
  illustration: <TimelineChartDraft />,
} as const;
const dateOptions = { timeZone: "UTC" } as const;
const weekday = new Intl.DateTimeFormat("en-US", {
  ...dateOptions,
  weekday: "short",
});
const longWeekday = new Intl.DateTimeFormat("en-US", {
  ...dateOptions,
  weekday: "long",
});
const fullDate = new Intl.DateTimeFormat("en-US", {
  ...dateOptions,
  month: "long",
  day: "numeric",
  year: "numeric",
});
const digits = new Intl.NumberFormat("en-US");

function dayDate(day: number) {
  return new Date(day * 86_400_000);
}

function isoCalendarDay(date: string) {
  if (!/^\d{4}-\d{2}-\d{2}$/u.test(date)) return NaN;
  const day = calendarDay(date);
  return Number.isFinite(day) && dayDate(day).toISOString().startsWith(date)
    ? day
    : NaN;
}

function firstName(name: string) {
  return name.trim().split(/\s+/u)[0] ?? "";
}

const healthLabels = { on: "On track", risk: "At risk", off: "Off track" };

function requestRecipient(
  deadline: Extract<ThisWeekDeadline, { kind: "request" }>,
  viewerId?: string,
) {
  return deadline.recipient.id === viewerId
    ? "you"
    : firstName(deadline.recipient.name);
}

function deadlineStatus(deadline: ThisWeekDeadline, viewerId?: string) {
  if (deadline.kind === "goal") return healthLabels[deadline.health];

  const recipient = requestRecipient(deadline, viewerId);
  return recipient ? `Waiting on ${recipient}` : "Waiting";
}

function describeDeadline(
  { deadline, day }: ScheduledDeadline,
  viewerId: string | undefined,
  locale: string,
) {
  const when = [
    fullDate.format(dayDate(day)),
    deadline.kind === "request" && deadline.time
      ? formats(locale).clockTime(deadline.time)
      : undefined,
  ]
    .filter(Boolean)
    .join(" by ");
  return `${deadline.title}, ${when}, ${deadlineStatus(deadline, viewerId)}`;
}

function agendaItem(
  deadline: ThisWeekDeadline,
  viewerId: string | undefined,
  plain: boolean,
): TimelineChartItem {
  const owner =
    deadline.kind === "goal"
      ? deadline.owner
      : `${deadline.asker} asks ${requestRecipient(deadline, viewerId)}`;
  const item = {
    id: deadline.id,
    label: deadline.title,
    context: deadline.space.name,
    due: deadline.due,
    owner: owner
      ? {
          label: owner,
          agendaLabel: deadline.kind === "goal" ? firstName(owner) : owner,
        }
      : undefined,
    state: plain
      ? undefined
      : {
          label: deadlineStatus(deadline, viewerId),
          content:
            deadline.kind === "goal" ? (
              <StatusLabel object="goal" state={deadline.health} />
            ) : (
              <StatusLabel
                object="request"
                state="waiting"
                who={deadline.recipient.name}
                viewer={
                  deadline.recipient.id === viewerId
                    ? deadline.recipient.name.trim()
                    : undefined
                }
              />
            ),
        },
  };
  return deadline.kind === "request" && deadline.time
    ? { ...item, kind: "point", time: deadline.time }
    : { ...item, kind: "span" };
}

function WeekStrip({
  today,
  deadlines,
  viewerId,
}: {
  today: number;
  deadlines: readonly ScheduledDeadline[];
  viewerId?: string;
}) {
  const locale = useLocale();
  const description = [
    `Today is ${fullDate.format(dayDate(today))}.`,
    ...deadlines.map((deadline) =>
      describeDeadline(deadline, viewerId, locale),
    ),
  ].join(" · ");

  return (
    <div
      className={styles.week}
      role="img"
      aria-label="This week"
      aria-description={description}
    >
      {Array.from({ length: weekLength }, (_, offset) => {
        const day = today + offset;
        const date = dayDate(day);
        const due = deadlines.filter((deadline) => deadline.day === day);
        return (
          <div
            className={styles.day}
            data-today={offset === 0 || undefined}
            key={day}
            aria-hidden="true"
          >
            <span className={styles.weekday}>{weekday.format(date)}</span>
            <b>{date.getUTCDate()}</b>
            <span className={styles.dots}>
              {due.slice(0, 4).map(({ deadline }) => (
                <span
                  key={deadline.id}
                  className={styles.dot}
                  data-health={
                    deadline.kind === "goal" ? deadline.health : undefined
                  }
                />
              ))}
            </span>
          </div>
        );
      })}
    </div>
  );
}

function WeekLead({
  deadlines,
  today,
}: {
  deadlines: readonly ScheduledDeadline[];
  today: number;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const first = deadlines[0];
  if (!first) return <p className={styles.lead}>No deadlines this week.</p>;

  const time =
    first.deadline.kind === "request" ? first.deadline.time : undefined;
  const when =
    first.day === today
      ? [
          relativeDue(t, first.day, today),
          time && `by ${formats(locale).clockTime(time)}`,
        ]
          .filter(Boolean)
          .join(", ")
      : longWeekday.format(dayDate(first.day));
  const count = deadlines.length;
  return (
    <p className={styles.lead} dir="auto">
      {digits.format(count)} {count === 1 ? "deadline" : "deadlines"}.{" "}
      <span>The first is {when}.</span>
    </p>
  );
}

function limitNote(
  deadlines: readonly ScheduledDeadline[],
  limit: number,
  viewerId: string | undefined,
  locale: string,
) {
  if (deadlines.length <= limit) return null;
  return (
    <VisuallyHidden>
      Also due:{" "}
      {deadlines
        .slice(limit)
        .map((deadline) => describeDeadline(deadline, viewerId, locale))
        .join(" · ")}
    </VisuallyHidden>
  );
}

export function ThisWeek({
  deadlines,
  today,
  viewerId,
  scopeIds,
  size = "M",
  state,
  seeAll,
  cardClassName,
  menu,
  ...frameProps
}: ThisWeekProps) {
  const locale = useLocale();
  const day = isoCalendarDay(today);
  const scheduled = deadlines
    .filter(({ space }) => !scopeIds?.length || scopeIds.includes(space.id))
    .map((deadline) => ({ deadline, day: isoCalendarDay(deadline.due) }))
    .filter(({ day }) => Number.isFinite(day))
    .sort(
      (first, second) =>
        first.day - second.day ||
        deadlineTime(first).localeCompare(deadlineTime(second)),
    );
  const week = scheduled.filter(
    (entry) => entry.day >= day && entry.day < day + weekLength,
  );
  const past = scheduled.filter(
    (entry) => entry.day < day && entry.deadline.kind === "goal",
  );
  const hasBody = week.length > 0 || (size === "L" && past.length > 0);
  const showStrip = size === "M" || size === "L";
  const limit = agendaLimits[size];
  const frameState =
    state?.kind === "empty"
      ? { ...emptyState, ...state }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : (!state || state.kind === "ready") && !hasBody
          ? emptyState
          : state;

  let body;
  if (!hasBody) {
    body = frameState?.kind === "stale" && (
      <div className={styles.empty}>
        <TimelineChartDraft />
        <p>{emptyState.message}</p>
      </div>
    );
  } else {
    const main = (
      <>
        {size !== "phone" && <WeekLead deadlines={week} today={day} />}
        {showStrip && (
          <WeekStrip today={day} deadlines={week} viewerId={viewerId} />
        )}
        <TimelineChart
          name={title}
          items={week.map(({ deadline }) =>
            agendaItem(deadline, viewerId, size === "S"),
          )}
          today={today}
          variant="agenda"
          agendaLimit={limit}
        />
        {!showStrip && limitNote(week, limit, viewerId, locale)}
      </>
    );
    body =
      size === "L" ? (
        <div className={styles.split}>
          <div className={styles.main}>{main}</div>
          <div className={styles.past}>
            <p className={styles.pastTitle}>Past deadline</p>
            {past.length > 0 ? (
              <TimelineChart
                name="Past deadline"
                items={past.map(({ deadline }) =>
                  agendaItem(deadline, viewerId, false),
                )}
                today={today}
                variant="agenda"
                agendaLimit={limit}
              />
            ) : (
              <p className={styles.pastEmpty}>No goal is past its deadline.</p>
            )}
            {limitNote(past, limit, viewerId, locale)}
          </div>
        </div>
      ) : (
        main
      );
  }

  return (
    <WidgetFrame
      {...frameProps}
      cardClassName={cx(styles.card, cardClassName)}
      title={title}
      icon={Calendar}
      size={size}
      state={frameState}
      menu={menu && { ...menu, order: undefined }}
      seeAll={
        size !== "S" && seeAll
          ? { ...seeAll, label: "See all deadlines" }
          : undefined
      }
      loadingPlaceholder={frameState?.kind === "loading" ? body : undefined}
    >
      {body}
    </WidgetFrame>
  );
}
