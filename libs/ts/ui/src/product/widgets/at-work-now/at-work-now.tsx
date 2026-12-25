"use client";

import { useTranslations } from "#translator";
import { Activity, FileText } from "lucide-react";
import { useState } from "react";
import { CountStrip } from "../../../patterns/count-strip";
import {
  WidgetFrame,
  type WidgetFrameProps,
} from "../../../patterns/widget-frame";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Tag } from "../../../primitives/tag";
import { Tile, type TileProps } from "../../../primitives/tile";
import { HarnessLogo } from "../../agents/harness-logo";
import { StatusLabel } from "../../shared/status-label";
import { TasksEnded, type AtWorkNowDay } from "./tasks-ended";
import styles from "./at-work-now.module.css";

const groups = [
  { id: "waiting", label: "Waiting on people" },
  { id: "working", label: "Working" },
  { id: "review", label: "To review" },
  { id: "failed-or-quiet", label: "Failed or quiet" },
] as const;

export type AtWorkNowGroup = (typeof groups)[number]["id"];
type Person = { id: string; name: string };
type Space = { id: string; name: string };
type Age = { minutes: number; label: string };

export interface AtWorkNowAgent {
  id: string;
  name: string;
  harness?: string;
  tone?: Exclude<TileProps["tone"], "inverse">;
  sponsor?: Person;
}

export type AtWorkNowRecord = {
  id: string;
  space: Space;
  agent: AtWorkNowAgent;
  goal?: string;
  age: Age;
  headline?: string;
} & (
  | { state: "waiting" | "working"; waitingOn?: Person }
  | { state: "review"; waitingOn?: Person; file?: string }
  | { state: "failed" | "quiet" }
);

export type AtWorkNowPresence = {
  agent: AtWorkNowAgent;
  space: Space;
} & ({ state: "idle" } | { state: "joined"; age: Age });

export type AtWorkNowOrder = "group" | "goal";

type SeeAllTarget =
  { href: string; onClick?: never } | { onClick: () => void; href?: never };

export type AtWorkNowProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "seeAll" | "loadingPlaceholder"
> & {
  records: readonly AtWorkNowRecord[];
  /** Agents with no live task. A join leads the list during its first 24 hours. */
  presence?: readonly AtWorkNowPresence[];
  /** Daily totals by space for the last 14 days. */
  days?: readonly AtWorkNowDay[];
  /** Space IDs for results. Frame scope chips can be supplied independently. */
  scopeIds?: readonly string[];
  viewer?: Person;
  order?: AtWorkNowOrder;
  /** Orders offered. Without `goal` the rows name no goal; with fewer than two there is no order menu. */
  orders?: readonly AtWorkNowOrder[];
  defaultOrder?: AtWorkNowOrder;
  onOrderChange?: (order: AtWorkNowOrder) => void;
  onOpen?: (record: AtWorkNowRecord) => void;
  seeAll?: SeeAllTarget;
  /** The words of See all. */
  seeAllLabel?: string;
  /** Tasks in each group, where `records` holds only some of them. */
  counts?: Readonly<Partial<Record<AtWorkNowGroup, number>>>;
  /** `records` is only part of the live work, so the headline's count is a floor. */
  atLeast?: boolean;
};

const orderOptions = [
  { value: "group", label: "By group" },
  { value: "goal", label: "By goal" },
] as const;

const limits = { S: 3, M: 5, L: 8, phone: 1 };
const count = new Intl.NumberFormat("en-US");
const alphabetic = new Intl.Collator("en-US");

function groupOf(state: AtWorkNowRecord["state"]): AtWorkNowGroup {
  return state === "failed" || state === "quiet" ? "failed-or-quiet" : state;
}

function waitsOn(record: AtWorkNowRecord) {
  return "waitingOn" in record ? record.waitingOn : undefined;
}

function waitingOnViewer(record: AtWorkNowRecord, viewer?: Person) {
  const recipient = waitsOn(record);
  return recipient !== undefined && recipient.id === viewer?.id;
}

function goalOf(record: AtWorkNowRecord) {
  return record.goal ?? "Unfiled";
}

function compareAgents(a: AtWorkNowRecord, b: AtWorkNowRecord) {
  return (
    alphabetic.compare(a.agent.name, b.agent.name) ||
    a.age.minutes - b.age.minutes ||
    alphabetic.compare(a.id, b.id)
  );
}

function sponsorOf(agent: AtWorkNowAgent, viewer?: Person) {
  if (!agent.sponsor) return null;
  return agent.sponsor.id === viewer?.id
    ? "you"
    : agent.sponsor.name.split(/\s+/u)[0];
}

const emptyState = {
  kind: "empty",
  content: <QuietAgents message="No agents joined yet" />,
} as const;

function WorkStatus({
  record,
  viewer,
}: {
  record: AtWorkNowRecord;
  viewer?: Person;
}) {
  const who = waitsOn(record)?.name;
  const waitingViewer = waitingOnViewer(record, viewer) ? who : undefined;
  if (record.state === "failed" || record.state === "quiet") {
    return (
      <StatusLabel
        object="task"
        state={record.state}
        since={record.state === "quiet" ? undefined : record.age.label}
      />
    );
  }
  if (record.state === "waiting") {
    return (
      <StatusLabel
        object="task"
        state="waiting"
        who={who}
        viewer={waitingViewer}
      />
    );
  }
  return who ? (
    <StatusLabel
      object="request"
      state="waiting"
      who={who}
      viewer={waitingViewer}
    />
  ) : null;
}

function WorkRow({
  record,
  compact,
  namesGoal,
  viewer,
  onOpen,
}: {
  record: AtWorkNowRecord;
  compact: boolean;
  namesGoal: boolean;
  viewer: AtWorkNowProps["viewer"];
  onOpen: AtWorkNowProps["onOpen"];
}) {
  const { agent } = record;
  const status = <WorkStatus record={record} viewer={viewer} />;
  const update =
    record.state === "review" && record.file ? (
      <Tag icon={FileText} className={styles.file} truncate={false}>
        {record.file}
      </Tag>
    ) : record.headline ? (
      <span className={styles.quote} dir="auto">
        “{record.headline}”
      </span>
    ) : null;
  const contents = (
    <>
      <Tile
        aria-hidden="true"
        letter={Array.from(agent.name)[0] ?? ""}
        tone={agent.tone}
        size="sm"
      />
      <span className={styles.rowText}>
        <span className={styles.byline}>
          <span className={styles.agent}>
            <strong>{agent.name}</strong>
            {agent.harness && (
              <HarnessLogo
                harness={agent.harness}
                namedBy={agent.name}
                presentation={onOpen ? "nested" : undefined}
              />
            )}
            {!compact && agent.sponsor && (
              <Avatar
                size="xs"
                className={styles.sponsor}
                role="img"
                aria-label={`Sponsored by ${agent.sponsor.name}`}
                title={agent.sponsor.name}
              >
                <AvatarFallback>
                  {Array.from(agent.sponsor.name)[0]}
                </AvatarFallback>
              </Avatar>
            )}
          </span>
          {!compact && namesGoal && (
            <span className={styles.goal}>{goalOf(record)}</span>
          )}
        </span>
        {update ? (
          <span className={styles.update}>{update}</span>
        ) : compact ? (
          status
        ) : null}
      </span>
      {!compact && <span className={styles.status}>{status}</span>}
      <span className={styles.age}>{record.age.label}</span>
    </>
  );
  const attributes = {
    className: styles.row,
    "data-compact": compact || undefined,
  };
  return (
    <li>
      {onOpen ? (
        <button
          type="button"
          {...attributes}
          onClick={() => {
            onOpen(record);
          }}
        >
          {contents}
        </button>
      ) : (
        <div {...attributes}>{contents}</div>
      )}
    </li>
  );
}

function JoinedRow({
  entry,
  viewer,
}: {
  entry: Extract<AtWorkNowPresence, { state: "joined" }>;
  viewer?: Person;
}) {
  const { agent } = entry;
  const sponsor = sponsorOf(agent, viewer);
  return (
    <li className={styles.row} data-compact>
      <Tile
        aria-hidden="true"
        letter={Array.from(agent.name)[0] ?? ""}
        tone={agent.tone}
        size="sm"
      />
      <div className={styles.rowText}>
        <p className={styles.update}>{agent.name} joined · no task yet</p>
        {(agent.harness || sponsor) && (
          <div className={styles.byline}>
            {agent.harness && (
              <HarnessLogo harness={agent.harness} namedBy={agent.name} />
            )}
            {sponsor && <span className={styles.goal}>for {sponsor}</span>}
          </div>
        )}
      </div>
      <span className={styles.age}>{entry.age.label}</span>
    </li>
  );
}

function QuietAgents({ message }: { message: string }) {
  return (
    <div className={styles.empty}>
      <span className={styles.emptyMarks} aria-hidden="true">
        <span />
        <span />
      </span>
      <p>{message}</p>
    </div>
  );
}

export function AtWorkNow({
  records,
  presence = [],
  days = [],
  scopeIds,
  viewer,
  size = "M",
  state,
  defaultOrder = "group",
  order,
  orders,
  onOrderChange,
  onOpen,
  seeAll,
  seeAllLabel,
  counts,
  atLeast,
  menu,
  ...frameProps
}: AtWorkNowProps) {
  const t = useTranslations();
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const options = orderOptions.filter(
    ({ value }) => orders?.includes(value) ?? true,
  );
  const namesGoal = options.some(({ value }) => value === "goal");
  const frameOrder = options.find(({ value }) => value === menu?.order?.value);
  const chosenOrder = frameOrder?.value ?? order ?? localOrder;
  const activeOrder = options.some(({ value }) => value === chosenOrder)
    ? chosenOrder
    : (options[0]?.value ?? "group");
  const inScope = (id: string) => !scopeIds?.length || scopeIds.includes(id);
  const scopedRecords = records.filter(({ space }) => inScope(space.id));
  const scopedPresence = presence.filter(({ space }) => inScope(space.id));
  const joins = scopedPresence
    .filter(
      (entry): entry is Extract<AtWorkNowPresence, { state: "joined" }> =>
        entry.state === "joined" && entry.age.minutes < 24 * 60,
    )
    .sort((a, b) => a.age.minutes - b.age.minutes);
  const agentCount = new Set(scopedRecords.map(({ agent }) => agent.id)).size;
  const spaces = new Map(
    scopedRecords.map(({ space }) => [space.id, space.name]),
  );
  const spaceName =
    spaces.size === 1 ? spaces.values().next().value : undefined;
  const grouped = groups.map(({ id, label }) => ({
    id,
    label,
    records: scopedRecords
      .filter(({ state }) => groupOf(state) === id)
      .sort(
        (a, b) =>
          (activeOrder === "goal"
            ? alphabetic.compare(goalOf(a), goalOf(b))
            : 0) || compareAgents(a, b),
      ),
  }));
  const compact = size === "S" || size === "phone";
  const remaining = Math.max(0, limits[size] - joins.length);
  const shown = grouped
    .flatMap(({ records: rows }) => rows)
    .slice(0, remaining);
  const workRow = (record: AtWorkNowRecord) => (
    <WorkRow
      key={record.id}
      record={record}
      compact={compact}
      namesGoal={namesGoal}
      viewer={viewer}
      onOpen={onOpen}
    />
  );
  const quiet = [
    ...new Map(
      scopedPresence.map(({ agent }) => [agent.id, agent.name]),
    ).values(),
  ];
  const history =
    size === "L" ? days.filter(({ spaceId }) => inScope(spaceId)) : [];
  const displayState =
    (state == null || state.kind === "ready") &&
    !agentCount &&
    !quiet.length &&
    !history.length
      ? emptyState
      : state;
  const body = (
    <div className={styles.content}>
      <div className={styles.main}>
        {agentCount > 0 && (
          <div className={styles.summary}>
            <p className={styles.lead} dir="auto">
              {atLeast && "At least "}
              {count.format(agentCount)} {agentCount === 1 ? "agent" : "agents"}{" "}
              at work
              {spaceName ? (
                <>
                  {" "}
                  <span>in {spaceName}.</span>
                </>
              ) : (
                "."
              )}
            </p>
            <CountStrip
              name="At work now by group"
              variant={size === "phone" ? "words" : "thin"}
              items={grouped.map(({ id, label, records: rows }) => ({
                id,
                label: label.toLowerCase(),
                count: counts?.[id] ?? rows.length,
              }))}
            />
          </div>
        )}
        {joins.length > 0 && (
          <ul className={styles.rows} role="list">
            {joins.slice(0, limits[size]).map((entry) => (
              <JoinedRow key={entry.agent.id} entry={entry} viewer={viewer} />
            ))}
          </ul>
        )}
        {compact && shown.length > 0 && (
          <ul className={styles.rows} role="list">
            {shown.map(workRow)}
          </ul>
        )}
        {!compact && shown.length > 0 && (
          <div className={styles.groups}>
            {grouped.map(({ id, label, records: all }) => {
              const rows = shown.filter(({ state }) => groupOf(state) === id);
              return rows.length ? (
                <div key={id}>
                  <p className={styles.groupLabel}>
                    {label} · {count.format(counts?.[id] ?? all.length)}
                  </p>
                  <ul className={styles.rows} role="list" aria-label={label}>
                    {rows.map(workRow)}
                  </ul>
                </div>
              ) : null;
            })}
          </div>
        )}
        {!agentCount &&
          !joins.length &&
          !quiet.length &&
          history.length > 0 && <QuietAgents message="No current agents" />}
        {!agentCount && !joins.length && quiet.length > 0 && (
          <QuietAgents
            message={`${count.format(quiet.length)} idle ${quiet.length === 1 ? "agent" : "agents"} · ${quiet.join(", ")}`}
          />
        )}
      </div>
      {history.length > 0 && <TasksEnded days={history} />}
    </div>
  );

  return (
    <WidgetFrame
      {...frameProps}
      title="At work now"
      icon={Activity}
      size={size}
      state={
        displayState?.kind === "loading"
          ? { shape: "rows", ...displayState }
          : displayState
      }
      menu={
        menu || options.length > 1
          ? {
              ...menu,
              order:
                options.length > 1
                  ? {
                      value: activeOrder,
                      options,
                      onChange: (value) => {
                        const next = options.find(
                          (item) => item.value === value,
                        )?.value;
                        if (!next) return;
                        setLocalOrder(next);
                        onOrderChange?.(next);
                        menu?.order?.onChange(next);
                      },
                    }
                  : undefined,
            }
          : undefined
      }
      seeAll={
        seeAll && {
          ...seeAll,
          label: seeAllLabel ?? t("ui.widgets.seeAllOnBoard"),
        }
      }
      loadingPlaceholder={
        state?.kind === "loading" && (agentCount || quiet.length)
          ? body
          : undefined
      }
    >
      {body}
    </WidgetFrame>
  );
}
