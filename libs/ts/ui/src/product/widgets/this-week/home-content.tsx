import { useLocale, useTranslations } from "#translator";
import {
  Pages,
  date,
  day,
  dueWords,
  healthWords,
  inScope,
  minute,
  requestAddress,
  spacePath,
  type HomeGoal,
  type WidgetContentProps,
  type WidgetRequest,
} from "@lorebay/ui/widget-content";
import { formats, useFormats } from "../../../format";
import css from "../widget-content/widget-content.module.css";

type Deadline = {
  id: string;
  kind: "goal" | "request";
  title: string;
  space: string;
  label: string;
  detail: string;
  href: string;
  at: number;
  health?: string;
};

type WeekSelection = Pick<
  WidgetContentProps,
  | "size"
  | "phone"
  | "scope"
  | "waiting"
  | "goals"
  | "filters"
  | "followAlong"
  | "fullList"
> & { data: { today: string; asOf: number; allGoals: readonly HomeGoal[] } };

function thisWeekEntries({
  size,
  phone,
  scope,
  waiting,
  goals = [],
  data,
  filters,
  followAlong,
  fullList,
}: WeekSelection) {
  const asOfDay = Date.parse(data.today);
  const subjectGoals = followAlong
    ? [
        ...goals,
        ...data.allGoals.filter(
          (goal) => !goals.some(({ key }) => key === goal.key),
        ),
      ]
    : goals;
  const end = asOfDay + 7 * day;
  const includeOverdue = fullList || (!phone && size === "L");
  const goalEntries =
    filters?.kind && filters.kind !== "goal"
      ? []
      : subjectGoals.flatMap((goal) => {
          const at = Date.parse(goal.due ?? "");
          return inScope(scope, goal.space) &&
            !["achieved", "dropped"].includes(goal.state) &&
            Number.isFinite(at) &&
            at < end &&
            (includeOverdue || at >= asOfDay)
            ? [{ goal, at }]
            : [];
        });
  const requestEntries =
    filters?.kind && filters.kind !== "request"
      ? []
      : (waiting ?? []).flatMap((request) => {
          const at = data.asOf + (request.due ?? NaN) * minute;
          return inScope(scope, request.target.spaceId) &&
            at >= data.asOf &&
            at < end
            ? [{ request, at }]
            : [];
        });
  return { asOfDay, goalEntries, requestEntries };
}

export function hasThisWeekDeadlines(input: WeekSelection) {
  const { goalEntries, requestEntries } = thisWeekEntries(input);
  return goalEntries.length > 0 || requestEntries.length > 0;
}

export function HomeThisWeek({
  size,
  phone,
  preview,
  scope,
  waiting,
  goals = [],
  data,
  spaces,
  order,
  filters,
  followAlong,
  fullList,
  onOpen,
}: WidgetContentProps & {
  data: {
    today: string;
    asOf: number;
    allGoals: readonly HomeGoal[];
    galleryRequests: readonly WidgetRequest[];
  };
}) {
  const t = useTranslations();
  const words = healthWords(t);
  const due = dueWords(t);
  const dayFormat = date(useLocale());
  const format = useFormats();
  const utcFormat = formats(format.locale, "UTC");
  const weekday = (at: number) => utcFormat.dateTime(at, { weekday: "short" });
  const { asOfDay, goalEntries, requestEntries } = thisWeekEntries({
    size,
    phone,
    scope,
    waiting: preview ? data.galleryRequests : waiting,
    goals,
    data,
    filters,
    followAlong,
    fullList,
  });
  const dates: Deadline[] = [
    ...goalEntries.map(({ goal, at }) => ({
      id: goal.key,
      kind: "goal" as const,
      title: goal.name,
      space: goal.space,
      label: t("ui.homeOnlyWidgets.thisWeek.goalLabel"),
      detail: words[goal.state] ?? goal.state,
      href: `${spacePath(spaces, goal.space)}/goals/${goal.key}`,
      at,
      health: goal.state,
    })),
    ...requestEntries.map(({ request, at }) => ({
      id: request.id,
      kind: "request" as const,
      title: request.target.title,
      space: request.target.spaceId,
      label: due[request.kind],
      detail: request.question,
      href: requestAddress(request),
      at,
    })),
  ].sort(
    (a, b) =>
      (order === "space" ? format.compare(a.space, b.space) : 0) || a.at - b.at,
  );
  const upcoming = dates.filter(({ at }) => at >= asOfDay);
  if (!dates.length || (phone && !fullList && !upcoming.length))
    return (
      <p className={css.compactEmpty}>
        <span aria-hidden="true" />{" "}
        {t("ui.homeOnlyWidgets.thisWeek.noDeadlines")}
      </p>
    );

  function deadlineRow(deadline: Deadline) {
    const dueDate = new Date(deadline.at);
    const when =
      deadline.at < asOfDay
        ? t("ui.homeOnlyWidgets.thisWeek.overdueWhen", {
            date: dayFormat.format(deadline.at),
          })
        : deadline.kind === "request" && deadline.at < asOfDay + day
          ? t("ui.homeOnlyWidgets.thisWeek.inWhen", {
              age: format.age((deadline.at - data.asOf) / minute),
            })
          : dayFormat.format(deadline.at);
    const spaceName =
      spaces.find(({ id }) => id === deadline.space)?.name ?? deadline.space;
    const body = (
      <>
        <span className={css.nextDate} aria-hidden="true">
          <span>{weekday(deadline.at)}</span>
          <strong>{format.number(dueDate.getUTCDate())}</strong>
        </span>
        <span className={css.nextWords}>
          <strong>
            <bdi>{deadline.title}</bdi>
          </strong>
          <span>
            {fullList
              ? t.rich("ui.homeOnlyWidgets.thisWeek.dueMetaInSpace", {
                  label: deadline.label,
                  space: spaceName,
                  time: () => (
                    <time dateTime={dueDate.toISOString()}>{when}</time>
                  ),
                  v: (chunks) => <bdi>{chunks}</bdi>,
                })
              : t.rich("ui.homeOnlyWidgets.thisWeek.dueMeta", {
                  label: deadline.label,
                  time: () => (
                    <time dateTime={dueDate.toISOString()}>{when}</time>
                  ),
                })}
          </span>
        </span>
      </>
    );
    return preview ? (
      <div className={css.nextDeadline} key={deadline.id}>
        {body}
      </div>
    ) : (
      <button
        key={deadline.id}
        type="button"
        className={css.nextDeadline}
        onClick={() => {
          onOpen(
            deadline.title,
            t("ui.homeOnlyWidgets.thisWeek.dueDetail", {
              detail: deadline.detail,
              date: dayFormat.format(deadline.at),
            }),
            deadline.href,
          );
        }}
      >
        {body}
      </button>
    );
  }
  const agenda = fullList ? dates : upcoming.slice(0, 3);
  return (
    <div className={css.weekPicture}>
      {!phone && !fullList && (
        <div
          className={css.calendar}
          role="img"
          aria-label={t("ui.homeOnlyWidgets.thisWeek.stripLabel")}
          data-size={size}
          aria-description={t(
            "ui.homeOnlyWidgets.thisWeek.homeStripDescription",
            {
              today: dayFormat.format(asOfDay),
              count: upcoming.length,
              hasItems: upcoming.length ? "yes" : "no",
              items: format.list(
                upcoming.map(({ at, title, label, health }) =>
                  t("ui.homeOnlyWidgets.thisWeek.stripItem", {
                    title: `\u2068${title}\u2069`,
                    label,
                    date: dayFormat.format(at),
                    hasHealth: health ? "yes" : "no",
                    health: health ? (words[health] ?? health) : "",
                  }),
                ),
                "dot",
              ),
            },
          )}
        >
          {Array.from({ length: 7 }, (_, index) => {
            const at = asOfDay + index * day;
            const deadlines = upcoming.filter(
              (item) => item.at >= at && item.at < at + day,
            );
            const dayWord = weekday(at);
            return (
              <div
                className={css.calendarDay}
                key={at}
                data-today={index === 0 || undefined}
                aria-hidden="true"
              >
                <span
                  className={css.dayName}
                  data-short={utcFormat.dateTime(at, { weekday: "narrow" })}
                >
                  {dayWord}
                </span>
                <strong>{format.number(new Date(at).getUTCDate())}</strong>
                <span className={css.dayMarks}>
                  {deadlines.slice(0, 4).map((deadline) => (
                    <span
                      key={deadline.id}
                      data-kind={deadline.kind}
                      data-health={deadline.health}
                    />
                  ))}
                  {deadlines.length > 4 && (
                    <small>
                      {t("ui.homeOnlyWidgets.thisWeek.moreCount", {
                        count: deadlines.length - 4,
                      })}
                    </small>
                  )}
                </span>
              </div>
            );
          })}
        </div>
      )}
      {fullList && (
        <p className={css.caption}>
          {t("ui.homeOnlyWidgets.thisWeek.deadlineCount", {
            count: dates.length,
          })}
        </p>
      )}
      {fullList ? (
        <Pages records={agenda}>{(page) => page.map(deadlineRow)}</Pages>
      ) : (
        agenda.map(deadlineRow)
      )}
      {!fullList &&
        !phone &&
        size === "L" &&
        dates
          .filter(({ at }) => at < asOfDay)
          .slice(0, 3)
          .map(deadlineRow)}
    </div>
  );
}
