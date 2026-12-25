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
import { useFormats } from "../../../format";
import css from "../widget-content/widget-content.module.css";

const weekday = new Intl.DateTimeFormat("en-US", {
  weekday: "short",
  timeZone: "UTC",
});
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
  const asOfDay = Date.parse(data.today);
  const subjectGoals = followAlong
    ? [
        ...goals,
        ...data.allGoals.filter(
          (goal) => !goals.some(({ key }) => key === goal.key),
        ),
      ]
    : goals;
  const dates: Deadline[] = [
    ...subjectGoals.flatMap((goal): Deadline[] => {
      if (
        !goal.due ||
        !inScope(scope, goal.space) ||
        ["achieved", "dropped"].includes(goal.state)
      )
        return [];
      const at = Date.parse(goal.due);
      if (
        !Number.isFinite(at) ||
        at >= asOfDay + 7 * day ||
        (at < asOfDay && size !== "L" && !fullList)
      )
        return [];
      return [
        {
          id: goal.key,
          kind: "goal",
          title: goal.name,
          space: goal.space,
          label: "Goal",
          detail: words[goal.state] ?? goal.state,
          href: `${spacePath(spaces, goal.space)}/goals/${goal.key}`,
          at,
          health: goal.state,
        },
      ];
    }),
    ...(preview ? data.galleryRequests : (waiting ?? [])).flatMap(
      (request): Deadline[] => {
        const at = data.asOf + (request.due ?? NaN) * minute;
        if (
          !Number.isFinite(at) ||
          at < data.asOf ||
          at >= asOfDay + 7 * day ||
          !inScope(scope, request.target.spaceId)
        )
          return [];
        return [
          {
            id: request.id,
            kind: "request",
            title: request.target.title,
            space: request.target.spaceId,
            label: due[request.kind],
            detail: request.question,
            href: requestAddress(request),
            at,
          },
        ];
      },
    ),
  ]
    .filter((item) => !filters?.kind || item.kind === filters.kind)
    .sort(
      (a, b) =>
        (order === "space" ? format.compare(a.space, b.space) : 0) ||
        a.at - b.at,
    );
  const upcoming = dates.filter(({ at }) => at >= asOfDay);
  if (!dates.length || (phone && !fullList && !upcoming.length))
    return (
      <p className={css.compactEmpty}>
        <span aria-hidden="true" /> No deadlines this week
      </p>
    );

  function deadlineRow(deadline: Deadline) {
    const dueDate = new Date(deadline.at);
    const when =
      deadline.at < asOfDay
        ? `${dayFormat.format(deadline.at)} · overdue`
        : deadline.kind === "request" && deadline.at < asOfDay + day
          ? `in ${format.age((deadline.at - data.asOf) / minute)}`
          : dayFormat.format(deadline.at);
    const body = (
      <>
        <span className={css.nextDate} aria-hidden="true">
          <span>{weekday.format(deadline.at)}</span>
          <strong>{dueDate.getUTCDate()}</strong>
        </span>
        <span className={css.nextWords}>
          <strong>
            <bdi>{deadline.title}</bdi>
          </strong>
          <span>
            {deadline.label} due{" "}
            <time dateTime={dueDate.toISOString()}>{when}</time>
            {fullList &&
              ` · ${spaces.find(({ id }) => id === deadline.space)?.name ?? deadline.space}`}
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
            `${deadline.detail} · Due ${dayFormat.format(deadline.at)}`,
            deadline.href,
          );
        }}
      >
        {body}
      </button>
    );
  }
  const agenda = fullList
    ? dates
    : phone
      ? upcoming.slice(0, 3)
      : upcoming.slice(0, 1);
  return (
    <div className={css.weekPicture}>
      {!phone && !fullList && (
        <div
          className={css.calendar}
          role="img"
          aria-label="Seven day deadline strip"
          data-size={size}
          aria-description={`Today is ${dayFormat.format(asOfDay)}. ${String(upcoming.length)} ${upcoming.length === 1 ? "deadline" : "deadlines"}. ${upcoming.map(({ at, title, label, health }) => `${title}, ${label} due ${dayFormat.format(at)}${health ? `, ${words[health] ?? health}` : ""}`).join(" · ")}`}
        >
          {Array.from({ length: 7 }, (_, index) => {
            const at = asOfDay + index * day;
            const deadlines = upcoming.filter(
              (item) => item.at >= at && item.at < at + day,
            );
            const dayWord = weekday.format(at);
            return (
              <div
                className={css.calendarDay}
                key={at}
                data-today={index === 0 || undefined}
                aria-hidden="true"
              >
                <span className={css.dayName} data-short={dayWord.slice(0, 2)}>
                  {dayWord}
                </span>
                <strong>{new Date(at).getUTCDate()}</strong>
                <span className={css.dayMarks}>
                  {deadlines.slice(0, 4).map((deadline) => (
                    <span
                      key={deadline.id}
                      data-kind={deadline.kind}
                      data-health={deadline.health}
                    />
                  ))}
                  {deadlines.length > 4 && (
                    <small>+{deadlines.length - 4}</small>
                  )}
                </span>
              </div>
            );
          })}
        </div>
      )}
      {fullList && (
        <p className={css.caption}>
          {dates.length} {dates.length === 1 ? "deadline" : "deadlines"}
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
