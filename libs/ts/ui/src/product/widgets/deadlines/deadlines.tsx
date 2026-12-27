import type { Translate } from "../../../../messages";
import { useLocale, useTranslations } from "#translator";
import { Hourglass } from "lucide-react";
import { formats } from "../../../format";
import { Figure } from "../../../patterns/figure";
import {
  TimelineChart,
  TimelineChartDraft,
  calendarDay,
  relativeDue,
  timelineChartTable,
  type TimelineChartHealth,
  type TimelineChartItem,
} from "../../../patterns/timeline-chart";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Tile, type TileProps } from "../../../primitives/tile";
import { cx } from "../../../styles/cx";
import { personInitials } from "../../shared/person-initials";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import { resolveStatusLabel } from "../../shared/status-label/status-label";
import styles from "./deadlines.module.css";

export type DeadlinePerson = {
  kind: "person";
  name: string;
  initial?: string;
  imageUrl?: string;
};

export type DeadlineActor =
  | DeadlinePerson
  | {
      kind: "agent";
      name: string;
      letter?: string;
      tone?: TileProps["tone"];
    };

type DeadlineRecordBase = { id: string; title: string; spaceId: string };
type GoalDeadlineDetails = {
  health: StatusState<"goal">;
  /** Plain health text for timeline mark labels and the figure table. */
  healthLabel: string;
  owner?: DeadlinePerson;
};

/** Dates are ISO YYYY-MM-DD calendar days. Request times use local HH:mm. */
export type DeadlineRecord = DeadlineRecordBase &
  (
    | ({ kind: "goal"; start?: string; due: string } & GoalDeadlineDetails)
    | ({
        kind: "standing-goal";
        ends: readonly [string, ...string[]];
      } & GoalDeadlineDetails)
    | {
        kind: "request";
        asker: DeadlineActor;
        recipient: string;
        /** Decides with `viewerId` whether the request waits on the reader, whatever the names. */
        recipientId?: string;
        due: string;
        time: string;
      }
  );

export type DeadlinesProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  /** Open deadlines in the caller's preferred timeline order. The agenda orders by due day. */
  records: readonly DeadlineRecord[];
  /** The current ISO calendar day in the space's time zone. */
  today: string;
  viewer?: string;
  /** The reader's ID. Without it and `recipientId`, `viewer` is compared with the recipient's name. */
  viewerId?: string;
  /** Saved Space IDs for results, independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  seeAll?:
    | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
    | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;
};

const windowDays = 28;
const phoneDays = 7;
const isolate = (text: string) => `\u2068${text}\u2069`;
const healthMarkers: Partial<Record<StatusState<"goal">, TimelineChartHealth>> =
  {
    on: "success",
    risk: "warning",
    off: "danger",
  };

function firstName(name: string) {
  return name.trim().split(/\s+/u)[0] ?? "";
}

function ownerMark(
  actor: DeadlineActor,
  agendaLabel?: string,
): TimelineChartItem["owner"] {
  const first = firstName(actor.name);
  const initial = Array.from(first)[0] ?? "";
  return actor.kind === "agent"
    ? {
        label: actor.name,
        agendaLabel,
        shape: "square",
        mark: (
          <Tile size="xs" letter={actor.letter ?? initial} tone={actor.tone} />
        ),
      }
    : {
        label: actor.name,
        agendaLabel: agendaLabel ?? first,
        mark: (
          <Avatar size="xs" aria-hidden="true">
            {actor.imageUrl && <AvatarImage src={actor.imageUrl} alt="" />}
            <AvatarFallback>
              {(actor.initial ?? personInitials(actor.name, 1)).toUpperCase()}
            </AvatarFallback>
          </Avatar>
        ),
      };
}

function waitsOnReader(
  { recipient, recipientId }: Extract<DeadlineRecord, { kind: "request" }>,
  viewer?: string,
  viewerId?: string,
) {
  return viewerId === undefined && recipientId === undefined
    ? recipient.trim() === viewer
    : viewerId !== undefined && recipientId === viewerId;
}

function chartItem(
  t: Translate,
  record: DeadlineRecord,
  viewer?: string,
  viewerId?: string,
): TimelineChartItem {
  const item = { id: record.id, label: record.title };
  if (record.kind === "request") {
    const recipientName = record.recipient.trim();
    const mine =
      recipientName !== "" && waitsOnReader(record, viewer, viewerId);
    const recipient = firstName(recipientName);
    const statusViewer = mine ? recipientName : undefined;
    return {
      ...item,
      kind: "point",
      due: record.due,
      time: record.time,
      owner: ownerMark(
        record.asker,
        t("ui.spaceOverview.deadlines.asksRecipient", {
          mine: mine ? "yes" : "no",
          asker: isolate(record.asker.name),
          recipient: isolate(recipient),
        }),
      ),
      state: {
        label:
          resolveStatusLabel(t, {
            object: "request",
            state: "waiting",
            who: record.recipient,
            viewer: statusViewer,
          })?.label ?? "",
        content: (
          <StatusLabel
            object="request"
            state="waiting"
            who={record.recipient}
            viewer={statusViewer}
          />
        ),
      },
    };
  }

  const goal = {
    ...item,
    owner: record.owner && ownerMark(record.owner),
    state: {
      label: record.healthLabel,
      content: <StatusLabel object="goal" state={record.health} />,
      health: healthMarkers[record.health],
    },
  };
  return record.kind === "standing-goal"
    ? { ...goal, kind: "weekly", ends: record.ends }
    : { ...goal, kind: "span", start: record.start, due: record.due };
}

function nextDay(record: DeadlineRecord, today: number) {
  if (record.kind !== "standing-goal") return calendarDay(record.due);
  return record.ends.reduce((next, date) => {
    const day = calendarDay(date);
    return day >= today && day < next ? day : next;
  }, Infinity);
}

type ScheduledRecord = { record: DeadlineRecord; due: number };

function timelineTakeaway(
  t: Translate,
  locale: string,
  rows: readonly ScheduledRecord[],
  today: number,
) {
  const overdue = rows.find(
    ({ record, due }) => record.kind === "goal" && due < today,
  );
  if (overdue) {
    return {
      takeaway: t.rich("ui.spaceOverview.deadlines.overdueTakeaway", {
        title: overdue.record.title,
        due: relativeDue(t, overdue.due, today),
        v: (chunks) => <bdi>{chunks}</bdi>,
      }),
    };
  }

  const ordered = [...rows].sort((a, b) => a.due - b.due);
  const nextRequest = rows
    .filter(({ due }) => due === today)
    .map(({ record }) => record)
    .filter((record) => record.kind === "request")
    .sort((a, b) => (a.time < b.time ? -1 : a.time > b.time ? 1 : 0))[0];
  const next = ordered.find(({ record }) => record.kind !== "request");
  if (nextRequest) {
    return {
      takeaway: t("ui.spaceOverview.deadlines.requestDueToday", {
        time: formats(locale).clockTime(nextRequest.time),
      }),
      continuation: next
        ? t.rich("ui.spaceOverview.deadlines.thenDue", {
            title: next.record.title,
            due: relativeDue(t, next.due, today),
            v: (chunks) => <bdi>{chunks}</bdi>,
          })
        : undefined,
    };
  }

  const first = ordered[0];
  return {
    takeaway: t.rich("ui.spaceOverview.deadlines.leadCount", {
      count: rows.length,
      s: (chunks) => chunks,
    }),
    continuation: first
      ? t.rich("ui.spaceOverview.deadlines.firstDue", {
          title: first.record.title,
          due: relativeDue(t, first.due, today),
          v: (chunks) => <bdi>{chunks}</bdi>,
        })
      : undefined,
  };
}

export function Deadlines({
  records,
  today,
  viewer,
  viewerId,
  scopeIds,
  size = "M",
  state,
  seeAll,
  cardClassName,
  ...frameProps
}: DeadlinesProps) {
  const t = useTranslations();
  const locale = useLocale();
  const name = t("ui.spaceOverview.deadlines.title");
  const emptyState = {
    kind: "empty",
    message: t("ui.spaceOverview.deadlines.empty"),
    illustration: <TimelineChartDraft />,
  } as const;
  const day = calendarDay(today);
  const scheduled = records
    .filter(({ spaceId }) => !scopeIds?.length || scopeIds.includes(spaceId))
    .map((record) => ({ record, due: nextDay(record, day) }))
    .filter(
      ({ record, due }) =>
        due <= day + windowDays && (due >= day || record.kind === "goal"),
    );
  const rows =
    size === "M"
      ? scheduled
          .filter(({ record }) => record.kind !== "standing-goal")
          .slice(0, 5)
      : size === "L"
        ? scheduled.slice(0, 8)
        : scheduled;
  const chartItems = rows.map(({ record }) =>
    chartItem(t, record, viewer, viewerId),
  );
  const noRowsState = scheduled.length
    ? { ...emptyState, message: t("ui.spaceOverview.deadlines.onlyStanding") }
    : emptyState;
  const frameState =
    state?.kind === "empty"
      ? { ...emptyState, ...state }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : (!state || state.kind === "ready") && !rows.length
          ? noRowsState
          : state;

  let body;
  if (rows.length) {
    if (size === "S") {
      body = (
        <>
          <p className={styles.lead} dir="auto">
            {t.rich("ui.spaceOverview.deadlines.leadCount", {
              count: rows.length,
              s: (chunks) => <span>{chunks}</span>,
            })}
          </p>
          <TimelineChart
            name={name}
            items={chartItems.map((item) => ({ ...item, state: undefined }))}
            today={today}
            variant="agenda"
            agendaLimit={3}
          />
        </>
      );
    } else if (size === "phone") {
      const dueSoon = scheduled.filter(
        ({ due }) => due >= day && due <= day + phoneDays,
      ).length;
      body = (
        <>
          <TimelineChart
            name={t("ui.spaceOverview.deadlines.nextDeadline")}
            items={chartItems}
            today={today}
            variant="agenda"
            agendaLimit={1}
          />
          <p className={styles.phoneCount}>
            {t("ui.spaceOverview.deadlines.dueNext7Days", { count: dueSoon })}
          </p>
        </>
      );
    } else {
      body = (
        <Figure
          className={styles.figure}
          name={t("ui.spaceOverview.deadlines.figureName")}
          {...timelineTakeaway(t, locale, rows, day)}
          table={timelineChartTable(t, chartItems, { today, locale })}
        >
          <TimelineChart
            name={name}
            items={chartItems}
            today={today}
            markers={size === "M" ? "health" : "owners"}
          />
        </Figure>
      );
    }
  }

  return (
    <WidgetFrame
      {...frameProps}
      cardClassName={cx(styles.card, cardClassName)}
      title={name}
      icon={Hourglass}
      size={size}
      state={frameState}
      seeAll={
        size !== "S" && seeAll
          ? { ...seeAll, label: t("ui.spaceOverview.deadlines.seeAll") }
          : undefined
      }
      loadingPlaceholder={
        size !== "S" && frameState?.kind === "loading" ? body : undefined
      }
    >
      {body}
    </WidgetFrame>
  );
}
