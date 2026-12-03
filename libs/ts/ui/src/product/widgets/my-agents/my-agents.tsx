"use client";

import { Bot, ChevronRight } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../../../icon";
import { BarSeries, type BarSeriesPoint } from "../../../patterns/bar-series";
import { CountStrip, type CountStripItem } from "../../../patterns/count-strip";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import { Button } from "../../../primitives/button";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { AgentRow, type AgentRowProps } from "../../agents/agent-row";
import type { SpendReport } from "../../agents/spend-figure";
import {
  TrackRecord,
  type TrackRecordCurrentWindow,
} from "../../agents/track-record";
import {
  HeldAnswer,
  holdAnswer,
  holdMilliseconds,
  type Held,
} from "../waiting-on-you/waiting-on-you-answer";
import styles from "./my-agents.module.css";

const verbs = {
  Question: "to answer",
  Approval: "to approve",
  Review: "to review",
  "Goal decision": "to decide",
} as const;

type AgentStatus = AgentRowProps["status"];
type BaseStatus = Exclude<AgentStatus["state"], "waiting-you">;
type AnswerOption = { id: string; label: string };
type TaskLabel = { key: string; title: string };

export type MyAgentsRequest = {
  /** Stable across refreshes and unique among the widget's requests. */
  id: string;
  question: string;
  age: string;
  ageMinutes: number;
  blocking?: boolean;
  figure?: string;
  target?: TaskLabel | string;
} & (
  | { kind: "Question"; options: readonly AnswerOption[] }
  | { kind: Exclude<keyof typeof verbs, "Question"> }
);

type MyAgentsSpendReport =
  | (Extract<SpendReport, { kind: "reported" }> & { amountPeriod?: never })
  | Exclude<SpendReport, { kind: "reported" }>;

export type MyAgentsRecord = Pick<
  AgentRowProps,
  "name" | "letter" | "tone" | "harness" | "provenance"
> & {
  id: string;
  spaceIds: readonly string[];
  status: Omit<AgentStatus, "state"> & { state: BaseStatus };
  age?: string;
  task?: TaskLabel & { space: string };
  update?: string;
  requests?: readonly MyAgentsRequest[];
  spend?: MyAgentsSpendReport;
  trackRecord?: TrackRecordCurrentWindow;
  toolCount?: number;
  reconnectTool?: string;
  /** Hour buckets from midnight, including hours with zero writes. */
  writes?: readonly BarSeriesPoint[];
};

export type MyAgentsOrder = "waiting" | "spend" | "activity";

export type MyAgentsAnswer = {
  agentId: string;
  requestId: string;
  optionId: string;
  text: string;
};

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type MyAgentsProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "seeAll" | "loadingPlaceholder"
> & {
  records: readonly MyAgentsRecord[];
  /** Scope for the data, independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  order?: MyAgentsOrder;
  defaultOrder?: MyAgentsOrder;
  onOrderChange?: (order: MyAgentsOrder) => void;
  onOpen?: (request: MyAgentsRequest, agent: MyAgentsRecord) => void;
  /** Commits a selected answer once the ten-second Undo window closes. */
  onAnswer?: (answer: MyAgentsAnswer) => void;
  onReconnect?: (agent: MyAgentsRecord) => void;
  bringIn?: Destination;
  seeAll?: Destination;
};

const orders = [
  { value: "waiting", label: "Waiting on you first" },
  { value: "spend", label: "Spend today" },
  { value: "activity", label: "Recent activity" },
] as const;
const groups = [
  "waiting on you",
  "failed or quiet",
  "working",
  "idle",
] as const;
const limits = { S: 3, M: 5, L: 8, phone: 1 };
const words = [
  "None",
  "One",
  "Two",
  "Three",
  "Four",
  "Five",
  "Six",
  "Seven",
  "Eight",
  "Nine",
];
const money = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});
const number = new Intl.NumberFormat("en-US");
const requestActionSelector = "[data-agent-action], [data-undo-answer] button";

type FocusTarget =
  | { phase: "undo"; requestId: string }
  | { phase: "answer"; requestId: string; optionId: string }
  | { phase: "recover"; agentId: string };

function groupFor(state: AgentStatus["state"]): 0 | 1 | 2 | 3 {
  if (state === "waiting-you") return 0;
  if (state === "failed" || state === "quiet") return 1;
  if (state === "idle") return 3;
  return 2;
}

function spending({ spend }: MyAgentsRecord) {
  return spend?.kind === "reported" ? spend.amount : -1;
}

function activity({ writes }: MyAgentsRecord) {
  return writes?.findLastIndex(({ value }) => value > 0) ?? -1;
}

function countLabel(count: number, noun: string) {
  return `${number.format(count)} ${noun}${count === 1 ? "" : "s"}`;
}

function spendLabel(spend: MyAgentsSpendReport) {
  if (spend.kind === "subscription") return "On a subscription";
  if (spend.kind === "stopped") return `Reports stopped ${spend.age} ago`;
  return `${money.format(spend.amount)} today`;
}

function TaskText({ task }: { task: TaskLabel }) {
  return (
    <>
      <span className={styles.taskKey}>{task.key}</span> {task.title}
    </>
  );
}

function AgentActivity({
  agent,
  max,
}: {
  agent: MyAgentsRecord;
  max?: number;
}) {
  const { name, writes, spend, trackRecord, spaceIds, toolCount } = agent;
  const items = [
    spend && <span key="spend">{spendLabel(spend)}</span>,
    trackRecord && (
      <TrackRecord key="track-record" current={trackRecord} variant="line" />
    ),
    toolCount !== undefined && (
      <span key="connections">
        {countLabel(spaceIds.length, "space")} <span aria-hidden="true">·</span>{" "}
        {countLabel(toolCount, "tool")}
      </span>
    ),
  ].filter(Boolean);
  if (!items.length && (max === undefined || !writes?.length)) return null;
  return (
    <>
      {max !== undefined && writes?.length ? (
        <BarSeries
          className={styles.writes}
          name={`${name}'s writes per hour today`}
          points={writes}
          size="word"
          unit="count"
          latestLabel=""
          max={max}
        />
      ) : null}
      {items.length > 0 && <div className={styles.dotted}>{items}</div>}
    </>
  );
}

function RequestDetail({
  request,
  held,
  onChoose,
  onUndo,
  onOpen,
}: {
  request: MyAgentsRequest;
  held?: Held;
  onChoose?: (option: AnswerOption) => void;
  onUndo: () => void;
  onOpen?: () => void;
}) {
  return (
    <div data-agent-request={request.id} className={styles.request}>
      {held ? (
        <div className={styles.outcome}>
          <HeldAnswer held={held} undo={onUndo} />
        </div>
      ) : (
        <>
          <div className={styles.requestText}>
            <p className={cx(styles.dotted, styles.meta)}>
              <span>{request.kind}</span>
              {request.blocking && <b>Blocking</b>}
              {request.target && (
                <span>
                  {typeof request.target === "string" ? (
                    request.target
                  ) : (
                    <TaskText task={request.target} />
                  )}
                </span>
              )}
            </p>
            <p className={styles.quote}>“{request.question}”</p>
          </div>
          {request.figure && (
            <span className={styles.amount}>{request.figure}</span>
          )}
          {request.kind === "Question" &&
          onChoose &&
          request.options.length > 0 ? (
            <div className={styles.actions}>
              {request.options.slice(0, 2).map((option, index) => (
                <Button
                  className={styles.choice}
                  key={option.id}
                  data-agent-action={option.id}
                  variant={index === 0 ? "primary" : "secondary"}
                  onClick={() => {
                    onChoose(option);
                  }}
                >
                  {option.label}
                </Button>
              ))}
            </div>
          ) : request.kind !== "Question" && onOpen ? (
            <div className={styles.actions}>
              <Button
                className={styles.choice}
                data-agent-action=""
                variant="secondary"
                onClick={onOpen}
              >
                Open
              </Button>
            </div>
          ) : null}
        </>
      )}
    </div>
  );
}

function BringIn({ destination }: { destination?: Destination }) {
  return (
    <div className={styles.empty}>
      <span className={styles.draft} aria-hidden="true">
        <i />
        <i />
      </span>
      <p>
        No agents yet
        {destination && (
          <>
            {" "}
            <span aria-hidden="true">·</span>{" "}
            <Button
              className={styles.link}
              variant="ghost"
              size="sm"
              onClick={destination.onClick}
              render={
                destination.href ? <a href={destination.href} /> : undefined
              }
            >
              Bring one{" "}
              <span className={styles.linkEnd}>
                in <Icon icon={ChevronRight} className={styles.chevron} />
              </span>
            </Button>
          </>
        )}
      </p>
    </div>
  );
}

export function MyAgents({
  records,
  scopeIds,
  size = "M",
  state,
  order,
  defaultOrder = "waiting",
  onOrderChange,
  onOpen,
  onAnswer,
  onReconnect,
  bringIn,
  seeAll,
  menu,
  cardClassName,
  ...frameProps
}: MyAgentsProps) {
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const [held, setHeld] = useState<ReadonlyMap<string, Held>>(new Map());
  const [settled, setSettled] = useState<ReadonlySet<string>>(new Set());
  const [announcement, setAnnouncement] = useState("");
  const timers = useRef(new Map<string, ReturnType<typeof setTimeout>>());
  const focus = useRef<FocusTarget>(undefined);
  const root = useRef<HTMLDivElement>(null);
  const commit = useRef(onAnswer);

  useLayoutEffect(() => {
    const pending = timers.current;
    return () => {
      for (const timer of pending.values()) clearTimeout(timer);
      pending.clear();
    };
  }, []);

  function requestElement(id: string) {
    return Array.from(
      root.current?.querySelectorAll<HTMLElement>("[data-agent-request]") ?? [],
    ).find((element) => element.dataset.agentRequest === id);
  }

  useLayoutEffect(() => {
    const target = focus.current;
    if (!target) return;
    focus.current = undefined;
    const host = root.current;
    let control: HTMLElement | null | undefined;
    if (target.phase === "recover") {
      const row = host?.querySelector(
        `[data-agent-row="${CSS.escape(target.agentId)}"]`,
      );
      control =
        row?.querySelector<HTMLElement>(requestActionSelector) ??
        row?.querySelector<HTMLElement>("[data-agent-reconnect]");
    } else {
      control =
        requestElement(target.requestId)?.querySelector<HTMLElement>(
          target.phase === "undo"
            ? "[data-undo-answer] button"
            : `[data-agent-action="${CSS.escape(target.optionId)}"]`,
        ) ?? host?.querySelector<HTMLElement>(requestActionSelector);
    }
    const heading = host?.querySelector<HTMLElement>("h2, h3, h4, h5, h6");
    (control ?? heading)?.focus({ preventScroll: true });
  });

  useLayoutEffect(() => {
    commit.current = onAnswer;
    const pending = timers.current;
    if (onAnswer || !pending.size) return;
    for (const [requestId, timer] of pending) {
      clearTimeout(timer);
      const element = requestElement(requestId);
      const row = element?.closest<HTMLElement>("[data-agent-row]");
      if (
        row?.dataset.agentRow &&
        element?.contains(row.ownerDocument.activeElement)
      ) {
        focus.current = { agentId: row.dataset.agentRow, phase: "recover" };
      }
    }
    pending.clear();
    setHeld(new Map());
    setAnnouncement("Answer canceled.");
  }, [onAnswer]);

  function choose(
    agent: MyAgentsRecord,
    request: MyAgentsRequest,
    option: AnswerOption,
  ) {
    const requestId = request.id;
    if (!commit.current || timers.current.has(requestId)) return;
    const answer = {
      agentId: agent.id,
      requestId,
      optionId: option.id,
      text: option.label,
    };
    const feedback = holdAnswer({ ...answer, kind: "option" });
    focus.current = { requestId, phase: "undo" };
    setHeld((previous) => new Map(previous).set(requestId, feedback));
    // The held answer announces itself; clearing lets a repeated Undo announce again.
    setAnnouncement("");
    const timer = setTimeout(() => {
      const deliver = commit.current;
      if (!deliver || timers.current.get(requestId) !== timer) return;
      timers.current.delete(requestId);
      const element = requestElement(requestId);
      if (element?.contains(element.ownerDocument.activeElement)) {
        focus.current = { agentId: agent.id, phase: "recover" };
      }
      setHeld((previous) => {
        const next = new Map(previous);
        next.delete(requestId);
        return next;
      });
      setSettled((previous) => new Set(previous).add(requestId));
      deliver(answer);
    }, holdMilliseconds);
    timers.current.set(requestId, timer);
  }

  function undo(requestId: string) {
    const timer = timers.current.get(requestId);
    const answer = held.get(requestId)?.answer;
    if (timer === undefined || answer?.kind !== "option") return;
    clearTimeout(timer);
    timers.current.delete(requestId);
    focus.current = { requestId, optionId: answer.optionId, phase: "answer" };
    setHeld((previous) => {
      const next = new Map(previous);
      next.delete(requestId);
      return next;
    });
    setAnnouncement("Answer undone.");
  }

  const frameOrder = orders.find(
    ({ value }) => value === menu?.order?.value,
  )?.value;
  const activeOrder = order ?? frameOrder ?? localOrder;
  const rows = records
    .filter(
      (agent) =>
        !scopeIds?.length || agent.spaceIds.some((id) => scopeIds.includes(id)),
    )
    .map((agent) => {
      const requests = (agent.requests ?? [])
        .filter((request) => !settled.has(request.id))
        .sort(
          (a, b) =>
            Number(Boolean(b.blocking)) - Number(Boolean(a.blocking)) ||
            b.ageMinutes - a.ageMinutes,
        );
      const pending = requests.find((request) => held.has(request.id));
      const oldest = requests.reduce<MyAgentsRequest | undefined>(
        (current, request) =>
          !current || request.ageMinutes > current.ageMinutes
            ? request
            : current,
        undefined,
      );
      const status: AgentStatus = oldest
        ? { state: "waiting-you" }
        : { ...agent.status, since: agent.status.since ?? agent.age };
      return {
        agent,
        status,
        request: pending ?? requests[0],
        age: oldest?.age ?? agent.age,
        group: groupFor(status.state),
      };
    })
    .sort(
      (a, b) =>
        (activeOrder === "spend" ? spending(b.agent) - spending(a.agent) : 0) ||
        (activeOrder === "activity"
          ? activity(b.agent) - activity(a.agent)
          : 0) ||
        a.group - b.group ||
        a.agent.name.localeCompare(b.agent.name),
    );
  const counts = groups.map((label, index) => ({
    id: label,
    label,
    count: rows.filter(({ group }) => group === index).length,
    loud: index === 0,
  }));
  const phoneCounts = new Map<string, CountStripItem>();
  for (const { group, request } of rows) {
    const label = request ? verbs[request.kind] : groups[group];
    const previous = phoneCounts.get(label);
    phoneCounts.set(label, {
      id: label,
      label,
      count: (previous?.count ?? 0) + 1,
      loud: Boolean(request),
    });
  }
  const waiting = rows.filter(({ group }) => group === 0).length;
  const waitLabel =
    waiting === 0
      ? rows.length === 2
        ? "Neither waits"
        : "None waits"
      : waiting === 2 && rows.length === 2
        ? "Both wait"
        : `${words[waiting] ?? number.format(waiting)} wait${waiting === 1 ? "s" : ""}`;
  const max = rows.reduce(
    (maximum, { agent }) =>
      agent.writes?.reduce(
        (value, point) => Math.max(value, point.value),
        maximum,
      ) ?? maximum,
    0,
  );
  const visible = rows.slice(0, limits[size]);
  const compact = size === "S";
  const phone = size === "phone";
  const desktopCount = (
    <div className={styles.summary}>
      <p className={styles.lead}>
        {countLabel(rows.length, "agent")}. <span>{waitLabel} on you.</span>
      </p>
      <CountStrip name="My agents by status" items={counts} />
    </div>
  );
  const empty = <BringIn destination={bringIn} />;
  const frameState =
    state?.kind === "empty"
      ? { ...state, content: state.content ?? empty }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : (!state || state.kind === "ready") && !rows.length
          ? { kind: "empty" as const, content: empty }
          : state;

  return (
    <div className={styles.surface} ref={root}>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      <WidgetFrame
        {...frameProps}
        title="My agents"
        icon={Bot}
        size={size}
        state={frameState}
        cardClassName={cx(styles.card, cardClassName)}
        seeAll={seeAll && { ...seeAll, label: "See all in My agents" }}
        menu={{
          ...menu,
          order: {
            value: activeOrder,
            options: orders,
            onChange: (value) => {
              const next = orders.find(
                (candidate) => candidate.value === value,
              )?.value;
              if (next === undefined) return;
              setLocalOrder(next);
              menu?.order?.onChange(next);
              onOrderChange?.(next);
            },
          },
        }}
      >
        {rows.length === 0 ? (
          empty
        ) : (
          <div className={styles.body} data-size={size}>
            {phone ? (
              <CountStrip
                name="My agents"
                items={[...phoneCounts.values()]}
                variant="words"
              />
            ) : (
              desktopCount
            )}
            <ul className={styles.rows} aria-label="Agents">
              {visible.map(({ agent, age, request, status }) => {
                const {
                  id,
                  name,
                  letter,
                  tone,
                  harness,
                  provenance,
                  task,
                  update,
                  reconnectTool,
                } = agent;
                const identity = {
                  name,
                  letter,
                  tone,
                  status,
                  age:
                    status.state === "quiet" || status.state === "idle"
                      ? undefined
                      : age,
                };
                return compact ? (
                  <AgentRow key={id} variant="compact" {...identity} />
                ) : (
                  <li key={id} data-agent-row={id}>
                    <AgentRow
                      {...identity}
                      variant="widget"
                      harness={harness}
                      provenance={provenance}
                      task={
                        task && (
                          <>
                            <TaskText task={task} /> · {task.space}
                          </>
                        )
                      }
                      connectionContent={
                        reconnectTool &&
                        (onReconnect ? (
                          <Button
                            className={styles.link}
                            data-agent-reconnect=""
                            variant="ghost"
                            size="sm"
                            onClick={() => {
                              onReconnect(agent);
                            }}
                          >
                            Reconnect in{" "}
                            <span className={styles.linkEnd}>
                              {reconnectTool}{" "}
                              <Icon
                                className={styles.chevron}
                                icon={ChevronRight}
                              />
                            </span>
                          </Button>
                        ) : (
                          <span>Reconnect in {reconnectTool}</span>
                        ))
                      }
                      activity={
                        !phone ? (
                          <AgentActivity
                            agent={agent}
                            max={size === "L" ? max : undefined}
                          />
                        ) : undefined
                      }
                      decision={
                        request ? (
                          <RequestDetail
                            key={request.id}
                            request={request}
                            held={held.get(request.id)}
                            onChoose={
                              onAnswer &&
                              ((option) => {
                                choose(agent, request, option);
                              })
                            }
                            onUndo={() => {
                              undo(request.id);
                            }}
                            onOpen={
                              onOpen &&
                              (() => {
                                onOpen(request, agent);
                              })
                            }
                          />
                        ) : update ? (
                          <p className={styles.update}>“{update}”</p>
                        ) : undefined
                      }
                    />
                  </li>
                );
              })}
            </ul>
          </div>
        )}
      </WidgetFrame>
    </div>
  );
}
