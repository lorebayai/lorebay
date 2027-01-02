"use client";

import { personInitials } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import { Radio } from "lucide-react";
import { useCallback, useState, useSyncExternalStore } from "react";
import { useFormats } from "../../../format";
import { StackedBar, type StackedBarPart } from "../../../patterns/stacked-bar";
import {
  WidgetFrame,
  type WidgetFrameProps,
} from "../../../patterns/widget-frame";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Tag } from "../../../primitives/tag";
import { Tile } from "../../../primitives/tile";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import {
  CheckPip,
  checkPipWords,
  type CheckPipItem,
} from "../../goals/check-pips";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import { StatusLabel } from "../../shared/status-label";
import styles from "./live-now.module.css";

type Person = { id: string; name: string };

export type LiveNowViewer = Person;

export type LiveNowAgent = Pick<
  AgentMarkProps,
  "name" | "letter" | "harness" | "tone"
> & { sponsor?: Person };

export type LiveNowPresence = Person & { initial?: string; imageUrl?: string };

export type LiveNowRequest = {
  id: string;
  question: string;
  recipient: Person;
  /** Set to false when the reader can see the request but has no in-place action. */
  canOpen?: boolean;
};

export type LiveNowTask = {
  key: string;
  title: string;
  /** Timestamp of the displayed update, in Unix milliseconds. */
  reportedAt: number;
} & (
  | { headline: string; waitingOn?: never }
  | { waitingOn: Person; headline?: never }
);

export type LiveNowTally = {
  chapters: readonly { number: number; label: string; tasksEnded?: number }[];
  checks: readonly CheckPipItem[];
  counts: { done: number; failed: number; working: number };
};

export type LiveNowItem = {
  key: string;
  title: string;
  spaceId: string;
  agent: LiveNowAgent;
  /** Start time and latest activity in Unix milliseconds. */
  startedAt: number;
  reportedAt: number;
  viewers?: readonly LiveNowPresence[];
  request?: LiveNowRequest;
  /** Distinct pending requests for the reader across this run and its folded tasks. */
  readerRequestCount?: number;
  tally?: LiveNowTally;
} & (
  | { kind: "goal"; headline: string; tasks: readonly LiveNowTask[] }
  | { kind: "task"; headline: string }
  | { kind: "quiet"; headline?: never }
);

export type LiveNowOrder = "asks-first" | "started-earliest";

export type LiveNowProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "seeAll" | "loadingPlaceholder"
> & {
  items: readonly LiveNowItem[];
  viewer: LiveNowViewer;
  /** Space IDs for results. Frame scope controls can be supplied independently. */
  scopeIds?: readonly string[];
  defaultOrder?: LiveNowOrder;
  order?: LiveNowOrder;
  onOrderChange?: (order: LiveNowOrder) => void;
  onOpen?: (item: LiveNowItem, request: LiveNowRequest) => void;
  seeAll?:
    { href: string; onClick?: never } | { onClick: () => void; href?: never };
  /** Reference time in Unix milliseconds for server-rendered age labels. */
  initialNow?: number;
};

const minute = 60_000;
const orderValues = ["asks-first", "started-earliest"] as const;
const limits = { S: 3, M: 5, L: 8, phone: 1 };

function ageLabel(
  timestamp: number,
  now: number | null,
  nowLabel: string,
  formatAge: (minutes: number) => string,
) {
  if (now === null) return undefined;
  const minutes = Math.floor((now - timestamp) / minute);
  if (minutes < 1) return nowLabel;
  return formatAge(minutes);
}

function Age({ timestamp, now }: { timestamp: number; now: number | null }) {
  const t = useTranslations();
  const format = useFormats();
  return (
    <time dateTime={new Date(timestamp).toISOString()}>
      {ageLabel(
        timestamp,
        now,
        t("ui.spaceOverview.liveNow.now"),
        format.age,
      ) ?? "—"}
    </time>
  );
}

function RequestStatus({ viewer }: { viewer: LiveNowViewer }) {
  return (
    <StatusLabel
      object="request"
      state="waiting"
      who={viewer.name}
      viewer={viewer.name}
    />
  );
}

function Here({ viewers }: { viewers: readonly LiveNowPresence[] }) {
  const t = useTranslations();
  const format = useFormats();
  return (
    <span className={styles.here}>
      <VisuallyHidden>
        {t("ui.spaceOverview.liveNow.lookingNow", {
          names: format.list(
            viewers.map(({ name }) => `\u2068${name}\u2069`),
            "comma",
          ),
        })}
      </VisuallyHidden>
      <span className={styles.faces} aria-hidden="true">
        {viewers.slice(0, 3).map(({ id, name, initial, imageUrl }) => (
          <Avatar key={id} size="xs">
            {imageUrl && <AvatarImage src={imageUrl} alt="" />}
            <AvatarFallback>
              {initial ?? personInitials(name, 1)}
            </AvatarFallback>
          </Avatar>
        ))}
        {viewers.length > 3 && (
          <span>
            {t("ui.spaceOverview.liveNow.moreViewers", {
              count: viewers.length - 3,
            })}
          </span>
        )}
        <span>{t("ui.spaceOverview.liveNow.here")}</span>
      </span>
    </span>
  );
}

function RunTally({
  tally,
  title,
  showBar,
}: {
  tally: LiveNowTally;
  title: string;
  showBar: boolean;
}) {
  const t = useTranslations();
  const { chapters, checks, counts } = tally;
  const parts: readonly StackedBarPart[] = [
    {
      id: "done",
      label: t("ui.spaceOverview.liveNow.stateDone"),
      tone: "success",
      count: counts.done,
    },
    {
      id: "failed",
      label: t("ui.spaceOverview.liveNow.stateFailed"),
      tone: "danger",
      count: counts.failed,
    },
    {
      id: "working",
      label: t("ui.spaceOverview.liveNow.stateWorking"),
      tone: "info",
      count: counts.working,
    },
  ];
  return (
    <>
      {chapters.length > 0 && (
        <ul
          className={styles.chapters}
          role="list"
          aria-label={t("ui.spaceOverview.liveNow.chapters")}
        >
          {chapters.map(({ number, label, tasksEnded }) => (
            <li key={number}>
              <span>
                {tasksEnded
                  ? t("ui.spaceOverview.liveNow.chapterTasksEnded", {
                      label,
                      count: tasksEnded,
                    })
                  : label}
              </span>
            </li>
          ))}
        </ul>
      )}
      {showBar && (
        <StackedBar
          className={styles.span}
          name={t("ui.spaceOverview.liveNow.tasksByState", {
            title: `\u2068${title}\u2069`,
          })}
          parts={parts}
          variant="state"
          legend={false}
        />
      )}
      {checks.length > 0 && (
        <p className={styles.checks}>
          {checks.map((check) => (
            <CheckPip
              key={check.key}
              state={check.state}
              size="md"
              aria-label={t("ui.spaceOverview.liveNow.checkLabel", {
                key: check.key,
                text: `\u2068${check.text}\u2069`,
                state: checkPipWords(t, check),
              })}
            />
          ))}
          <span>
            {t("ui.spaceOverview.liveNow.checksCount", {
              passed: checks.filter(({ state }) => state === "passed").length,
              total: checks.length,
            })}
          </span>
        </p>
      )}
    </>
  );
}

function Dot() {
  return (
    <span className={styles.dot} aria-hidden="true">
      {" "}
      ·{" "}
    </span>
  );
}

function Update({ item, now }: { item: LiveNowItem; now: number | null }) {
  const t = useTranslations();
  const format = useFormats();
  return item.kind === "quiet" ? (
    <StatusLabel
      object="task"
      state="quiet"
      since={ageLabel(
        item.reportedAt,
        now,
        t("ui.spaceOverview.liveNow.now"),
        format.age,
      )}
    />
  ) : (
    <span className={styles.quote} dir="auto">
      {t.rich("ui.spaceOverview.liveNow.quoted", {
        text: item.headline,
        bdi: (chunks) => <bdi>{chunks}</bdi>,
      })}
    </span>
  );
}

function FoldedTasks({
  tasks,
  now,
  viewer,
}: {
  tasks: readonly LiveNowTask[];
  now: number | null;
  viewer: LiveNowViewer;
}) {
  const t = useTranslations();
  return (
    <ul
      className={styles.tasks}
      role="list"
      aria-label={t("ui.spaceOverview.liveNow.liveTasks")}
    >
      {tasks.map(({ key, title, reportedAt, waitingOn, headline }) => (
        <li key={key}>
          <Tag>{key}</Tag> <bdi>{title}</bdi>
          <Dot />
          {waitingOn ? (
            <StatusLabel
              object="task"
              state="waiting"
              who={waitingOn.name}
              viewer={waitingOn.id === viewer.id ? viewer.name : undefined}
            />
          ) : (
            <span>
              {t.rich("ui.spaceOverview.liveNow.quoted", {
                text: headline,
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </span>
          )}
          <Dot />
          <Age timestamp={reportedAt} now={now} />
        </li>
      ))}
    </ul>
  );
}

type RunProps = {
  item: LiveNowItem;
  request?: LiveNowRequest;
  viewer: LiveNowViewer;
  now: number | null;
};

function CompactRun({
  item,
  request,
  viewer,
  now,
  onOpen,
}: RunProps & { onOpen: LiveNowProps["onOpen"] }) {
  const t = useTranslations();
  const { agent } = item;
  return (
    <li className={styles.compact}>
      <Tile
        aria-hidden="true"
        letter={agent.letter ?? personInitials(agent.name, 1)}
        tone={agent.tone}
        size="sm"
      />
      <div className={styles.compactText}>
        <p className={styles.compactTitle}>
          <strong dir="auto">{item.title}</strong>
          <VisuallyHidden>
            {t("ui.spaceOverview.liveNow.agentSuffix", {
              agent: `\u2068${agent.name}\u2069`,
            })}
          </VisuallyHidden>
          {request && (
            <>
              <Dot />
              <RequestStatus viewer={viewer} />
            </>
          )}
        </p>
        <p className={styles.compactUpdate}>
          <Update item={item} now={now} />
        </p>
      </div>
      <span className={styles.age}>
        <Age timestamp={item.reportedAt} now={now} />
      </span>
      {request && request.canOpen !== false && onOpen && (
        <button
          type="button"
          className={styles.compactOpen}
          aria-label={t("ui.spaceOverview.liveNow.openRequest", {
            title: `\u2068${item.title}\u2069`,
            question: `\u2068${request.question}\u2069`,
          })}
          onClick={() => {
            onOpen(item, request);
          }}
        />
      )}
    </li>
  );
}

function DetailedRun({
  item,
  request,
  viewer,
  now,
  wide,
  onOpen,
}: RunProps & { wide: boolean; onOpen: LiveNowProps["onOpen"] }) {
  const t = useTranslations();
  const { agent, viewers } = item;
  return (
    <li className={styles.run}>
      <div className={styles.byline}>
        <strong className={styles.title} dir="auto">
          {item.title}
        </strong>
        <Tag>{item.key}</Tag>
        <AgentMark
          name={agent.name}
          letter={agent.letter}
          tone={agent.tone}
          harness={agent.harness}
          sponsor={agent.sponsor?.id === viewer.id ? viewer.name : undefined}
          viewer={viewer.name}
        />
        {viewers && viewers.length > 0 && <Here viewers={viewers} />}
      </div>
      {item.tally && (
        <RunTally
          tally={item.tally}
          title={item.title}
          showBar={wide && item.kind === "goal"}
        />
      )}
      {request && (
        <div className={styles.request}>
          <RequestStatus viewer={viewer} />
          <span>
            {t.rich("ui.spaceOverview.liveNow.quoted", {
              text: request.question,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
          {request.canOpen !== false && onOpen && (
            <Button
              size="sm"
              className={styles.open}
              aria-label={t("ui.spaceOverview.liveNow.openRun", {
                title: `\u2068${item.title}\u2069`,
              })}
              onClick={() => {
                onOpen(item, request);
              }}
            >
              {t("ui.spaceOverview.liveNow.open")}
            </Button>
          )}
        </div>
      )}
      {item.kind === "quiet" ? (
        <div className={styles.quiet}>
          <Update item={item} now={now} />
        </div>
      ) : (
        <p className={styles.report}>
          <span className={styles.reportLine}>
            <Update item={item} now={now} />
            <span className={styles.reportAge}>
              <Dot />
              <Age timestamp={item.reportedAt} now={now} />
            </span>
          </span>
        </p>
      )}
      {item.kind === "goal" && item.tasks.length > 0 && (
        <FoldedTasks tasks={item.tasks} now={now} viewer={viewer} />
      )}
    </li>
  );
}

function useMinuteClock(active: boolean, initialNow?: number) {
  const [origin] = useState(Date.now);
  const snapshot = useCallback(() => {
    return origin + Math.floor((Date.now() - origin) / minute) * minute;
  }, [origin]);
  const fallback = useCallback(() => initialNow ?? null, [initialNow]);
  const subscribe = useCallback(
    (update: () => void) => {
      if (!active) return () => {};
      let timer: number;
      const schedule = () => {
        timer = window.setTimeout(
          () => {
            schedule();
            update();
          },
          Math.max(1, snapshot() + minute - Date.now()),
        );
      };
      schedule();
      return () => {
        window.clearTimeout(timer);
      };
    },
    [active, snapshot],
  );
  return useSyncExternalStore(subscribe, snapshot, fallback);
}

export function LiveNow({
  items,
  scopeIds,
  viewer,
  size = "M",
  state,
  defaultOrder = "asks-first",
  order,
  onOrderChange,
  onOpen,
  initialNow,
  seeAll,
  menu,
  ...frameProps
}: LiveNowProps) {
  const t = useTranslations();
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const orders = [
    {
      value: "asks-first",
      label: t("ui.spaceOverview.liveNow.orderAsksFirst"),
    },
    {
      value: "started-earliest",
      label: t("ui.spaceOverview.liveNow.orderStartedEarliest"),
    },
  ] as const;
  const frameOrder = orderValues.find((value) => value === menu?.order?.value);
  const activeOrder = frameOrder ?? order ?? localOrder;
  const rows = items
    .filter(({ spaceId }) => !scopeIds?.length || scopeIds.includes(spaceId))
    .map((item) => {
      const request =
        item.request?.recipient.id === viewer.id ? item.request : undefined;
      return {
        item,
        request,
        askCount: item.readerRequestCount ?? Number(Boolean(request)),
      };
    })
    .sort(
      (a, b) =>
        Number(b.askCount > 0) - Number(a.askCount > 0) ||
        (activeOrder === "started-earliest"
          ? a.item.startedAt - b.item.startedAt
          : b.item.reportedAt - a.item.reportedAt),
    );
  const now = useMinuteClock(
    rows.length > 0 &&
      (state == null || state.kind === "ready" || state.kind === "stale"),
    initialNow,
  );
  const askCount = rows.reduce((total, row) => total + row.askCount, 0);
  const compact = size === "S" || size === "phone";
  const emptyState = {
    kind: "empty",
    content: (
      <div className={styles.empty}>
        <span aria-hidden="true" />
        <p>{t("ui.spaceOverview.liveNow.empty")}</p>
      </div>
    ),
  } as const;
  const displayState =
    !rows.length && (state == null || state.kind === "ready")
      ? emptyState
      : state;
  const body = (
    <>
      <p className={styles.lead} dir="auto">
        {t.rich("ui.spaceOverview.liveNow.lead", {
          running: rows.length,
          asks: askCount,
          muted: (chunks) => <span>{chunks}</span>,
        })}
      </p>
      <ul
        className={styles.rows}
        role="list"
        aria-label={t("ui.spaceOverview.liveNow.runningWork")}
      >
        {rows
          .slice(0, limits[size])
          .map(({ item, request }) =>
            compact ? (
              <CompactRun
                key={`${item.spaceId}/${item.kind}/${item.key}`}
                item={item}
                request={request}
                now={now}
                viewer={viewer}
                onOpen={onOpen}
              />
            ) : (
              <DetailedRun
                key={`${item.spaceId}/${item.kind}/${item.key}`}
                item={item}
                request={request}
                now={now}
                viewer={viewer}
                wide={size === "L"}
                onOpen={onOpen}
              />
            ),
          )}
      </ul>
    </>
  );

  return (
    <WidgetFrame
      {...frameProps}
      title={t("ui.spaceOverview.liveNow.title")}
      icon={Radio}
      size={size}
      state={
        displayState?.kind === "loading"
          ? { shape: "rows", ...displayState }
          : displayState
      }
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: orders,
          onChange: (value) => {
            const next = orderValues.find((item) => item === value);
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
      seeAll={
        seeAll && { ...seeAll, label: t("ui.spaceOverview.liveNow.seeAll") }
      }
      loadingPlaceholder={rows.length > 0 ? body : undefined}
    >
      {body}
    </WidgetFrame>
  );
}
