import { personFirstName } from "../../shared/person-initials";
import { useLocale, useTranslations } from "#translator";
import { Calendar } from "lucide-react";
import type { Translate } from "../../../../messages";
import { formats } from "../../../format";
import { healthWords } from "../widget-content";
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

const weekLength = 7;
const agendaLimits = { S: 3, M: 3, L: 3, phone: 3 } as const;
const shortWeekdayOptions = { timeZone: "UTC", weekday: "short" } as const;
const longWeekdayOptions = { timeZone: "UTC", weekday: "long" } as const;
const fullDateOptions = {
  timeZone: "UTC",
  month: "long",
  day: "numeric",
  year: "numeric",
} as const;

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
  return personFirstName(name);
}

function requestRecipient(
  t: Translate,
  deadline: Extract<ThisWeekDeadline, { kind: "request" }>,
  viewerId?: string,
) {
  return deadline.recipient.id === viewerId
    ? t("ui.homeOnlyWidgets.thisWeek.you")
    : firstName(deadline.recipient.name);
}

function deadlineStatus(
  t: Translate,
  deadline: ThisWeekDeadline,
  viewerId?: string,
) {
  if (deadline.kind === "goal") {
    const words = healthWords(t);
    return words[deadline.health] ?? deadline.health;
  }

  const self = deadline.recipient.id === viewerId;
  const recipient = self ? "" : firstName(deadline.recipient.name);
  return t("ui.homeOnlyWidgets.thisWeek.waitingOn", {
    self: self ? "yes" : "no",
    hasRecipient: recipient ? "yes" : "no",
    recipient: `\u2068${recipient}\u2069`,
  });
}

function describeDeadline(
  t: Translate,
  { deadline, day }: ScheduledDeadline,
  viewerId: string | undefined,
  locale: string,
) {
  const format = formats(locale, "UTC");
  const date = format.dateTime(dayDate(day), fullDateOptions);
  const when =
    deadline.kind === "request" && deadline.time
      ? t("ui.homeOnlyWidgets.thisWeek.dateByTime", {
          date,
          time: format.clockTime(deadline.time),
        })
      : date;
  return t("ui.homeOnlyWidgets.thisWeek.describeDeadline", {
    title: `\u2068${deadline.title}\u2069`,
    when,
    status: deadlineStatus(t, deadline, viewerId),
  });
}

function agendaItem(
  t: Translate,
  deadline: ThisWeekDeadline,
  viewerId: string | undefined,
  plain: boolean,
): TimelineChartItem {
  const owner =
    deadline.kind === "goal"
      ? deadline.owner
      : t("ui.homeOnlyWidgets.thisWeek.asksRecipient", {
          asker: `\u2068${deadline.asker}\u2069`,
          recipient:
            deadline.recipient.id === viewerId
              ? requestRecipient(t, deadline, viewerId)
              : `\u2068${requestRecipient(t, deadline, viewerId)}\u2069`,
        });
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
          label: deadlineStatus(t, deadline, viewerId),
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
  const t = useTranslations();
  const locale = useLocale();
  const format = formats(locale, "UTC");
  const description = t("ui.homeOnlyWidgets.thisWeek.stripDescription", {
    today: format.dateTime(dayDate(today), fullDateOptions),
    hasItems: deadlines.length ? "yes" : "no",
    items: format.list(
      deadlines.map((deadline) =>
        describeDeadline(t, deadline, viewerId, locale),
      ),
      "dot",
    ),
  });

  return (
    <div
      className={styles.week}
      role="img"
      aria-label={t("ui.homeOnlyWidgets.thisWeek.title")}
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
            <span className={styles.weekday}>
              {format.dateTime(date, shortWeekdayOptions)}
            </span>
            <b>{format.number(date.getUTCDate())}</b>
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
  const format = formats(locale, "UTC");
  const first = deadlines[0];
  if (!first)
    return (
      <p className={styles.lead}>
        {t("ui.homeOnlyWidgets.thisWeek.noDeadlinesPeriod")}
      </p>
    );

  const time =
    first.deadline.kind === "request" ? first.deadline.time : undefined;
  const relative = relativeDue(t, first.day, today);
  const when =
    first.day === today
      ? time
        ? t("ui.homeOnlyWidgets.thisWeek.byTime", {
            relative,
            time: format.clockTime(time),
          })
        : relative
      : format.dateTime(dayDate(first.day), longWeekdayOptions);
  return (
    <p className={styles.lead} dir="auto">
      {t.rich("ui.homeOnlyWidgets.thisWeek.leadCount", {
        count: deadlines.length,
        when,
        muted: (chunks) => <span>{chunks}</span>,
      })}
    </p>
  );
}

function limitNote(
  t: Translate,
  deadlines: readonly ScheduledDeadline[],
  limit: number,
  viewerId: string | undefined,
  locale: string,
) {
  if (deadlines.length <= limit) return null;
  return (
    <VisuallyHidden>
      {t("ui.homeOnlyWidgets.thisWeek.alsoDue", {
        items: formats(locale, "UTC").list(
          deadlines
            .slice(limit)
            .map((deadline) => describeDeadline(t, deadline, viewerId, locale)),
          "dot",
        ),
      })}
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
  const t = useTranslations();
  const locale = useLocale();
  const format = formats(locale, "UTC");
  const title = t("ui.homeOnlyWidgets.thisWeek.title");
  const emptyState = {
    kind: "empty" as const,
    message: t("ui.homeOnlyWidgets.thisWeek.noDeadlines"),
    illustration: <TimelineChartDraft />,
  };
  const day = isoCalendarDay(today);
  const scheduled = deadlines
    .filter(({ space }) => !scopeIds?.length || scopeIds.includes(space.id))
    .map((deadline) => ({ deadline, day: isoCalendarDay(deadline.due) }))
    .filter(({ day }) => Number.isFinite(day))
    .sort(
      (first, second) =>
        first.day - second.day ||
        format.compare(deadlineTime(first), deadlineTime(second)),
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
            agendaItem(t, deadline, viewerId, size === "S"),
          )}
          today={today}
          variant="agenda"
          agendaLimit={limit}
        />
        {!showStrip && limitNote(t, week, limit, viewerId, locale)}
      </>
    );
    const pastTitle = t("ui.homeOnlyWidgets.thisWeek.pastDeadline");
    body =
      size === "L" ? (
        <div className={styles.split}>
          <div className={styles.main}>{main}</div>
          <div className={styles.past}>
            <p className={styles.pastTitle}>{pastTitle}</p>
            {past.length > 0 ? (
              <TimelineChart
                name={pastTitle}
                items={past.map(({ deadline }) =>
                  agendaItem(t, deadline, viewerId, false),
                )}
                today={today}
                variant="agenda"
                agendaLimit={limit}
              />
            ) : (
              <p className={styles.pastEmpty}>
                {t("ui.homeOnlyWidgets.thisWeek.noPastDeadlines")}
              </p>
            )}
            {limitNote(t, past, limit, viewerId, locale)}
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
          ? { ...seeAll, label: t("ui.homeOnlyWidgets.thisWeek.seeAll") }
          : undefined
      }
      loadingPlaceholder={frameState?.kind === "loading" ? body : undefined}
    >
      {body}
    </WidgetFrame>
  );
}
