"use client";

import { useTranslations } from "#translator";
import { Activity, ChevronRight, FileText } from "lucide-react";
import { useState, type ReactNode } from "react";
import type { Translate } from "../../../../messages";
import { useFormats, type Formats } from "../../../format";
import { Icon } from "../../../icon";
import { CountStrip } from "../../../patterns/count-strip";
import {
  WidgetFrame,
  type WidgetFrameProps,
} from "../../../patterns/widget-frame";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Tag } from "../../../primitives/tag";
import { Tile, type TileProps } from "../../../primitives/tile";
import { HarnessLogo } from "../../agents/harness-logo";
import { AgentFace, AgentStatus, type AgentStatusTone } from "./agent-row";
import { personFirstName, personInitials } from "../../shared/person-initials";
import { StatusLabel } from "../../shared/status-label";
import { TasksEnded, type AtWorkNowDay } from "./tasks-ended";
import styles from "./at-work-now.module.css";

const groupIds = ["failed-or-quiet", "waiting", "working", "review"] as const;

export type AtWorkNowGroup = (typeof groupIds)[number];

const isolate = (text: string) => `\u2068${text}\u2069`;

function groupLabel(t: Translate, id: AtWorkNowGroup) {
  switch (id) {
    case "waiting":
      return t("ui.widgets.atWorkNow.groupWaiting");
    case "working":
      return t("ui.widgets.atWorkNow.groupWorking");
    case "review":
      return t("ui.widgets.atWorkNow.groupReview");
    case "failed-or-quiet":
      return t("ui.widgets.atWorkNow.groupFailedOrQuiet");
  }
}

function groupStripLabel(t: Translate, id: AtWorkNowGroup) {
  switch (id) {
    case "waiting":
      return t("ui.widgets.atWorkNow.stripWaiting");
    case "working":
      return t("ui.widgets.atWorkNow.stripWorking");
    case "review":
      return t("ui.widgets.atWorkNow.stripReview");
    case "failed-or-quiet":
      return t("ui.widgets.atWorkNow.stripFailedOrQuiet");
  }
}
type Person = { id: string; name: string };
type Space = { id: string; name: string };
type Age = { minutes: number; label: string };

export interface AtWorkNowAgent {
  id: string;
  name: string;
  bareName?: string;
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
  /** Optional urgent notice rendered at the top of the card body (e.g. failed tasks link). */
  headerNotice?: ReactNode;
};

const orderValues = ["group", "goal"] as const;

const limits = { S: 3, M: 3, L: 3, phone: 3 };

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

function goalOf(record: AtWorkNowRecord, t: Translate) {
  return record.goal ?? t("ui.widgets.atWorkNow.unfiled");
}

function compareAgents(
  a: AtWorkNowRecord,
  b: AtWorkNowRecord,
  format: Formats,
) {
  return (
    format.compare(a.agent.name, b.agent.name) ||
    a.age.minutes - b.age.minutes ||
    format.compare(a.id, b.id)
  );
}

function sponsorOf(agent: AtWorkNowAgent, t: Translate, viewer?: Person) {
  if (!agent.sponsor) return null;
  return agent.sponsor.id === viewer?.id
    ? t("ui.widgets.atWorkNow.you")
    : personFirstName(agent.sponsor.name);
}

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
  singleLine = false,
  showStatus = !compact,
  namesGoal,
  viewer,
  onOpen,
}: {
  record: AtWorkNowRecord;
  compact: boolean;
  singleLine?: boolean;
  showStatus?: boolean;
  namesGoal: boolean;
  viewer: AtWorkNowProps["viewer"];
  onOpen: AtWorkNowProps["onOpen"];
}) {
  const t = useTranslations();
  const { agent } = record;
  const status = <WorkStatus record={record} viewer={viewer} />;
  const update =
    !singleLine && record.state === "review" && record.file ? (
      <Tag icon={FileText} className={styles.file} truncate={false}>
        {record.file}
      </Tag>
    ) : record.headline ? (
      singleLine ? (
        <span className={styles.inlineTask} dir="auto">
          {record.headline}
        </span>
      ) : (
        <span className={styles.quote} dir="auto">
          {t.rich("ui.widgets.atWorkNow.quoted", {
            text: record.headline,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </span>
      )
    ) : null;
  const waiter = waitsOn(record);
  const waitsOnMe =
    record.state === "waiting" && waitingOnViewer(record, viewer);
  const statusTone: AgentStatusTone =
    record.state === "waiting"
      ? waitsOnMe || !waiter
        ? "waiting"
        : "neutral"
      : record.state === "working"
        ? "working"
        : record.state === "failed"
          ? "failed"
          : "neutral";
  const statusWord =
    record.state === "waiting"
      ? waitsOnMe
        ? t("ui.shared.statusLabel.waitingOnYou")
        : waiter
          ? t("ui.shared.statusLabel.waitingOn", {
              self: "no",
              name: isolate(waiter.name),
            })
          : t("ui.widgets.atWorkNow.stateWaiting")
      : record.state === "working"
        ? t("ui.widgets.atWorkNow.stateWorking")
        : record.state === "review"
          ? t("ui.widgets.atWorkNow.groupReview")
          : record.state === "failed"
            ? t("ui.widgets.atWorkNow.stateFailed")
            : t("ui.widgets.atWorkNow.stateQuiet");
  const contents = singleLine ? (
    <>
      <AgentFace
        agent={{
          name: agent.bareName ?? agent.name,
          harness: agent.harness,
          tone: agent.tone,
        }}
        size="roster"
      />
      <span className={styles.singleLineBody}>
        <span className={styles.agent}>
          <strong>{agent.name}</strong>
        </span>
        {update && <span className={styles.singleLineTask}>{update}</span>}
        <span className={styles.singleLineStatus}>
          <AgentStatus label={statusWord} tone={statusTone} variant="home" />
        </span>
      </span>
    </>
  ) : (
    <>
      <Tile
        aria-hidden="true"
        letter={personInitials(agent.bareName ?? agent.name, 1)}
        tone={agent.tone}
        size="sm"
      />
      <span className={styles.rowBody}>
        <span className={styles.rowText}>
          <span className={styles.byline}>
            <span className={styles.agent}>
              <strong>{agent.name}</strong>
              {agent.harness && (
                <HarnessLogo
                  harness={agent.harness}
                  namedBy={agent.bareName ?? agent.name}
                  presentation={onOpen ? "nested" : undefined}
                />
              )}
              {!compact &&
                agent.sponsor &&
                (!agent.bareName || agent.name === agent.bareName) && (
                  <Avatar
                    size="xs"
                    className={styles.sponsor}
                    role="img"
                    aria-label={t("ui.widgets.atWorkNow.sponsoredBy", {
                      name: isolate(agent.sponsor.name),
                    })}
                    title={agent.sponsor.name}
                  >
                    <AvatarFallback>
                      {personInitials(agent.sponsor.name, 1)}
                    </AvatarFallback>
                  </Avatar>
                )}
            </span>
            {!compact && namesGoal && (
              <span className={styles.goal}>{goalOf(record, t)}</span>
            )}
          </span>
          {update ? (
            <span className={styles.update}>{update}</span>
          ) : !showStatus ? (
            status
          ) : null}
        </span>
        <span className={styles.rowMeta}>
          {showStatus && <span className={styles.status}>{status}</span>}
          <span className={styles.age}>{record.age.label}</span>
        </span>
      </span>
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
  const t = useTranslations();
  const { agent } = entry;
  const sponsor =
    agent.bareName && agent.name !== agent.bareName
      ? null
      : sponsorOf(agent, t, viewer);
  return (
    <li className={styles.row} data-compact>
      <Tile
        aria-hidden="true"
        letter={personInitials(agent.bareName ?? agent.name, 1)}
        tone={agent.tone}
        size="sm"
      />
      <div className={styles.rowBody}>
        <div className={styles.rowText}>
          <p className={styles.update}>
            {t.rich("ui.widgets.atWorkNow.joinedNoTask", {
              name: agent.name,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </p>
          {(agent.harness || sponsor) && (
            <div className={styles.byline}>
              {agent.harness && (
                <HarnessLogo
                  harness={agent.harness}
                  namedBy={agent.bareName ?? agent.name}
                />
              )}
              {sponsor && (
                <span className={styles.goal}>
                  {t.rich("ui.widgets.atWorkNow.forSponsor", {
                    sponsor,
                    v: (chunks) => <bdi>{chunks}</bdi>,
                  })}
                </span>
              )}
            </div>
          )}
        </div>
        <span className={styles.age}>{entry.age.label}</span>
      </div>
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
  headerNotice,
  menu,
  ...frameProps
}: AtWorkNowProps) {
  const t = useTranslations();
  const format = useFormats();
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const orderOptions = [
    { value: orderValues[0], label: t("ui.widgets.atWorkNow.orderGroup") },
    { value: orderValues[1], label: t("ui.widgets.atWorkNow.orderGoal") },
  ] as const;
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
  const agentCount = new Set(
    scopedRecords.flatMap(({ agent, state }) =>
      state === "working" || state === "waiting" ? [agent.id] : [],
    ),
  ).size;
  const spaces = new Map(
    scopedRecords.map(({ space }) => [space.id, space.name]),
  );
  const spaceName =
    spaces.size === 1 ? spaces.values().next().value : undefined;
  const grouped = groupIds.map((id) => ({
    id,
    label: groupLabel(t, id),
    stripLabel: groupStripLabel(t, id),
    records: scopedRecords
      .filter(({ state }) => groupOf(state) === id)
      .sort(
        (a, b) =>
          (id === "failed-or-quiet"
            ? Number(b.state === "failed") - Number(a.state === "failed")
            : 0) ||
          (activeOrder === "goal"
            ? format.compare(goalOf(a, t), goalOf(b, t))
            : 0) ||
          compareAgents(a, b, format),
      ),
  }));
  const compact = frameProps.plainHeading || size === "S" || size === "phone";
  const rowLimit = frameProps.plainHeading ? limits.S : limits[size];
  const allRows = grouped.flatMap(({ records: rows }) => rows);
  const failedRows = allRows.filter(({ state }) => state === "failed");
  const showInlineFailed = Boolean(
    frameProps.plainHeading &&
    !headerNotice &&
    !atLeast &&
    failedRows.length > 0,
  );
  const hideFailedRows = Boolean(
    frameProps.plainHeading && (headerNotice || showInlineFailed),
  );
  const reservedFailed = hideFailedRows ? [] : failedRows.slice(0, rowLimit);
  const joinsBudget = Math.max(0, rowLimit - reservedFailed.length);
  const shownJoins = joins.slice(0, joinsBudget);
  const otherBudget = Math.max(
    0,
    rowLimit - shownJoins.length - reservedFailed.length,
  );
  const otherRows = allRows
    .filter(({ state }) => state !== "failed")
    .slice(0, otherBudget);
  const workRow = (record: AtWorkNowRecord) => (
    <WorkRow
      key={record.id}
      record={record}
      compact={compact}
      singleLine={Boolean(frameProps.plainHeading)}
      showStatus={frameProps.plainHeading || !compact}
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
  const emptyState = {
    kind: "empty" as const,
    content: <QuietAgents message={t("ui.widgets.atWorkNow.noAgentsJoined")} />,
  };
  const displayState =
    (state == null || state.kind === "ready") &&
    !scopedRecords.length &&
    !quiet.length &&
    !history.length
      ? emptyState
      : state;
  const lead = spaceName
    ? t.rich(
        atLeast
          ? "ui.widgets.atWorkNow.leadAtLeastInSpace"
          : "ui.widgets.atWorkNow.leadInSpace",
        {
          count: agentCount,
          space: spaceName,
          s: (chunks) => <span>{chunks}</span>,
          v: (chunks) => <bdi>{chunks}</bdi>,
        },
      )
    : t(
        atLeast
          ? "ui.widgets.atWorkNow.leadAtLeast"
          : "ui.widgets.atWorkNow.lead",
        { count: agentCount },
      );
  const body = (
    <div className={styles.content}>
      <div className={styles.main}>
        {headerNotice}
        {showInlineFailed &&
          (seeAll?.href ? (
            <a className={styles.failedLink} href={seeAll.href}>
              <span className={styles.failedLabel}>
                <span className={styles.failedDot} aria-hidden="true" />
                {t("ui.widgets.atWorkNow.tallyFailed", {
                  count: failedRows.length,
                })}
              </span>
              <Icon icon={ChevronRight} className={styles.failedChevron} />
            </a>
          ) : (
            <p className={styles.failedCount}>
              <span className={styles.failedDot} aria-hidden="true" />
              {t("ui.widgets.atWorkNow.tallyFailed", {
                count: failedRows.length,
              })}
            </p>
          ))}
        {scopedRecords.length > 0 && !frameProps.plainHeading && (
          <div className={styles.summary}>
            {(!atLeast || agentCount > 0) && (
              <p className={styles.lead} dir="auto">
                {lead}
              </p>
            )}
            <CountStrip
              name={t("ui.widgets.atWorkNow.byGroupName")}
              variant={size === "phone" ? "words" : "thin"}
              items={grouped.map(({ id, stripLabel, records: rows }) => ({
                id,
                label: stripLabel,
                count: counts?.[id] ?? rows.length,
              }))}
            />
          </div>
        )}
        {compact && reservedFailed.length > 0 && (
          <ul className={styles.rows} role="list">
            {reservedFailed.map(workRow)}
          </ul>
        )}
        {!compact && reservedFailed.length > 0 && (
          <ul
            className={styles.rows}
            role="list"
            aria-label={groupLabel(t, "failed-or-quiet")}
          >
            {reservedFailed.map(workRow)}
          </ul>
        )}
        {shownJoins.length > 0 && (
          <ul className={styles.rows} role="list">
            {shownJoins.map((entry) => (
              <JoinedRow key={entry.agent.id} entry={entry} viewer={viewer} />
            ))}
          </ul>
        )}
        {compact && otherRows.length > 0 && (
          <ul className={styles.rows} role="list">
            {otherRows.map(workRow)}
          </ul>
        )}
        {!compact && otherRows.length > 0 && (
          <div className={styles.groups}>
            {grouped.map(({ id, label, records: all }) => {
              const rows = otherRows.filter(
                ({ state }) => groupOf(state) === id,
              );
              return rows.length ? (
                <div key={id}>
                  <p className={styles.groupLabel}>
                    {t("ui.widgets.atWorkNow.groupCount", {
                      label,
                      count: format.number(counts?.[id] ?? all.length),
                    })}
                  </p>
                  <ul className={styles.rows} role="list" aria-label={label}>
                    {rows.map(workRow)}
                  </ul>
                </div>
              ) : null;
            })}
          </div>
        )}
        {!scopedRecords.length &&
          !joins.length &&
          !quiet.length &&
          history.length > 0 && (
            <QuietAgents message={t("ui.widgets.atWorkNow.noCurrentAgents")} />
          )}
        {!scopedRecords.length && !joins.length && quiet.length > 0 && (
          <QuietAgents
            message={t("ui.widgets.atWorkNow.idleAgents", {
              count: quiet.length,
              names: format.list(quiet.map(isolate), "comma"),
            })}
          />
        )}
      </div>
      {history.length > 0 && <TasksEnded days={history} />}
    </div>
  );

  return (
    <WidgetFrame
      {...frameProps}
      title={t("ui.widgets.atWorkNow.title")}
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
        !frameProps.plainHeading && seeAll
          ? {
              ...seeAll,
              label: seeAllLabel ?? t("ui.widgets.seeAllOnBoard"),
            }
          : undefined
      }
      loadingPlaceholder={
        state?.kind === "loading" && (scopedRecords.length || quiet.length)
          ? body
          : undefined
      }
    >
      {body}
    </WidgetFrame>
  );
}
