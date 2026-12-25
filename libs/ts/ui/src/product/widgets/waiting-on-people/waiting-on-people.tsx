"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { Users } from "lucide-react";
import { useState } from "react";
import { BarSeries, barSeriesTable } from "../../../patterns/bar-series";
import { CountStrip, type CountStripItem } from "../../../patterns/count-strip";
import { EmptyState } from "../../../patterns/empty-state";
import { Figure } from "../../../patterns/figure";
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
import { Button } from "../../../primitives/button";
import { Tile, type TileProps } from "../../../primitives/tile";
import { cx } from "../../../styles/cx";
import { HarnessLogo } from "../../agents/harness-logo";
import { StatusLabel } from "../../shared/status-label";
import styles from "./waiting-on-people.module.css";

const title = "Waiting on people";
const verbs = {
  Question: "answer",
  "Blocked goal": "answer",
  Approval: "approve",
  Review: "review",
  Result: "review",
  Proposal: "review",
  "Goal decision": "decide",
  Achievement: "decide",
  Ownership: "decide",
} as const;
const orders = [
  { value: "yours-first", label: "Yours first" },
  { value: "person", label: "By person" },
] as const;
const number = new Intl.NumberFormat("en-US");
const minutesPerDay = 24 * 60;

type Space = { id: string; name: string };
type Person = {
  id: string;
  name: string;
  firstName?: string;
  initials?: string;
  avatarUrl?: string;
};

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type WaitingOnPeopleOrder = (typeof orders)[number]["value"];

export type WaitingOnPeopleRecord = {
  id: string;
  space: Space;
  recipient: Person;
  agent: {
    name: string;
    letter?: string;
    tone?: Exclude<TileProps["tone"], "inverse">;
    harness?: string;
    sponsor?: string;
  };
  kind: keyof typeof verbs;
  question: string;
  age: string;
  /** Nonnegative minutes elapsed at the widget's reporting date. */
  ageMinutes: number;
  blocking?: boolean;
  target?: { label: string; key?: string };
  /** Whether the recipient has permission to act on this particular request. */
  canAct?: boolean;
};

export type WaitingOnPeopleProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "seeAll" | "loadingPlaceholder"
> & {
  /** Every open request visible to the reader, including those waiting on others. */
  records: readonly WaitingOnPeopleRecord[];
  reader: Pick<Person, "id" | "name">;
  /** Space shown by the Overview context, if any. */
  space?: Space;
  audience?: "editor" | "viewer";
  /** Saved Space IDs for the results, independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  /** Reporting date (YYYY-MM-DD) at which request ages were measured. */
  today: string;
  order?: WaitingOnPeopleOrder;
  defaultOrder?: WaitingOnPeopleOrder;
  onOrderChange?: (order: WaitingOnPeopleOrder) => void;
  onAnswer?: (record: WaitingOnPeopleRecord) => void;
  onOpen?: (record: WaitingOnPeopleRecord) => void;
  seeAll?: Destination;
};

function firstName(name: string) {
  return name.trim().split(/\s+/u)[0];
}

function initial(name: string) {
  return Array.from(name.trim())[0] ?? "";
}

function summarize(records: readonly WaitingOnPeopleRecord[]) {
  const counts = { answer: 0, approve: 0, review: 0, decide: 0 };
  const recipients = new Map<string, { person: Person; count: number }>();
  let blocking = 0;
  let oldest: WaitingOnPeopleRecord | undefined;

  for (const record of records) {
    counts[verbs[record.kind]] += 1;
    blocking += Number(record.blocking ?? false);
    if (!oldest || record.ageMinutes > oldest.ageMinutes) oldest = record;
    const recipient = recipients.get(record.recipient.id);
    if (recipient) recipient.count += 1;
    else
      recipients.set(record.recipient.id, {
        person: record.recipient,
        count: 1,
      });
  }
  return { counts, recipients: [...recipients.values()], blocking, oldest };
}

function compareOwner(a: Person, b: Person, readerId: string) {
  return Number(b.id === readerId) - Number(a.id === readerId);
}

function RecipientCounts({
  people,
  readerId,
}: {
  people: ReturnType<typeof summarize>["recipients"];
  readerId: string;
}) {
  const format = useFormats();
  return (
    <ul
      className={styles.faces}
      aria-label="Open requests by recipient"
      role="list"
    >
      {people
        .sort(
          ({ person: a }, { person: b }) =>
            compareOwner(a, b, readerId) || format.compare(a.name, b.name),
        )
        .slice(0, 5)
        .map(({ person, count }) => (
          <li key={person.id}>
            <Avatar aria-hidden="true" size="sm">
              {person.avatarUrl && (
                <AvatarImage src={person.avatarUrl} alt="" />
              )}
              <AvatarFallback>
                {person.initials ?? initial(person.name)}
              </AvatarFallback>
            </Avatar>
            <b title={person.name}>
              {person.id === readerId
                ? "You"
                : (person.firstName ?? firstName(person.name))}
            </b>
            <span>{number.format(count)}</span>
          </li>
        ))}
    </ul>
  );
}

function WaitingPersonRow({
  record,
  reader,
  action,
}: {
  record: WaitingOnPeopleRecord;
  reader: WaitingOnPeopleProps["reader"];
  action?: (record: WaitingOnPeopleRecord) => void;
}) {
  const { agent, kind, blocking, target, question, age, recipient } = record;
  const label = kind === "Question" ? "Answer" : "Open";
  return (
    <li className={styles.row} data-request-id={record.id}>
      <Tile
        letter={agent.letter ?? initial(agent.name)}
        tone={agent.tone}
        size="sm"
      />
      <div className={styles.rowBody}>
        <p className={styles.meta}>
          <span>
            <b>{agent.name}</b>
            {agent.harness && (
              <>
                {" "}
                <HarnessLogo
                  harness={agent.harness}
                  namedBy={agent.name}
                  presentation="nested"
                />
              </>
            )}
            {agent.sponsor && (
              <>
                {" "}
                for{" "}
                {agent.sponsor === reader.name
                  ? "you"
                  : firstName(agent.sponsor)}
              </>
            )}
          </span>
          <span>{kind}</span>
          {blocking && <b>Blocking</b>}
          {target && (
            <span>
              {target.key && (
                <>
                  <span className={styles.key}>{target.key}</span>{" "}
                </>
              )}
              {target.label}
            </span>
          )}
        </p>
        <p className={styles.question} title={question}>
          {question}
        </p>
      </div>
      <StatusLabel
        className={styles.recipient}
        object="request"
        state="waiting"
        who={recipient.name}
        viewer={recipient.id === reader.id ? recipient.name : undefined}
      />
      <span className={styles.age}>{age}</span>
      {action && (
        <Button
          className={styles.rowAction}
          size="sm"
          aria-label={`${label}: ${question}`}
          onClick={() => {
            action(record);
          }}
        >
          {label}
        </Button>
      )}
    </li>
  );
}

export function RequestAges({
  ages,
  oldest,
}: {
  /** Minutes each open request has waited. */
  ages: readonly number[];
  /** The longest wait, as its row prints it. */
  oldest: string;
}) {
  const t = useTranslations();
  if (!ages.length) return null;
  const counts = new Map<number, number>();
  for (const minutes of ages) {
    // A clock running behind the server's can make a new request's age negative.
    const days = Math.max(0, Math.min(14, Math.floor(minutes / minutesPerDay)));
    counts.set(days, (counts.get(days) ?? 0) + 1);
  }
  const points = Array.from({ length: 15 }, (_, index) => {
    const days = 14 - index;
    return {
      id: String(days),
      label:
        days === 14
          ? "14 days or more"
          : days === 0
            ? "Under 1 day"
            : `${String(days)} ${days === 1 ? "day" : "days"}`,
      value: counts.get(days) ?? 0,
    };
  });
  const name = "Open requests by age";
  return (
    <Figure
      name={name}
      takeaway={`The oldest has waited ${oldest}.`}
      table={barSeriesTable(t, points, {
        caption: name,
        periodColumn: "Days waiting",
        valueColumn: "Open requests",
        latestLabel: "",
        unit: "count",
      })}
    >
      <BarSeries
        name={name}
        points={points}
        latestLabel=""
        unit="count"
        values="peak"
        ticks="ends"
      />
    </Figure>
  );
}

function EmptyWaitingOnPeople() {
  return (
    <EmptyState
      className={styles.spaceEmpty}
      reason="widget"
      placement="inline"
      description={null}
      title={
        <span className={styles.emptyLine}>
          <span className={styles.hollow} aria-hidden="true">
            <Avatar size="sm" variant="hollow" />
            <Avatar size="sm" variant="hollow" />
            <Avatar size="sm" variant="hollow" />
          </span>
          Nothing here waits on anyone
        </span>
      }
    />
  );
}

export function WaitingOnPeople({
  records,
  reader,
  space,
  audience = "editor",
  scopeIds,
  // eslint-disable-next-line @typescript-eslint/no-unused-vars -- The required reporting date must stay out of the forwarded frame props.
  today,
  size = "M",
  state,
  order,
  defaultOrder = "yours-first",
  onOrderChange,
  onAnswer,
  onOpen,
  seeAll,
  menu,
  cardClassName,
  ...frameProps
}: WaitingOnPeopleProps) {
  const format = useFormats();
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const frameOrder = orders.find(({ value }) => value === menu?.order?.value);
  const activeOrder = frameOrder?.value ?? order ?? localOrder;

  const scoped = records.filter(
    (record) =>
      (!space || record.space.id === space.id) &&
      (!scopeIds?.length || scopeIds.includes(record.space.id)),
  );
  const { counts, recipients, blocking, oldest } = summarize(scoped);
  const total = scoped.length;
  const phone = size === "phone";
  const compact = size === "S" || phone;

  const items: CountStripItem[] = [
    ...(phone
      ? [{ id: "waiting", label: "waiting", count: total, segment: false }]
      : Object.entries(counts).map(([id, count]) => ({
          id,
          label: `to ${id}`,
          count,
        }))),
    {
      id: "blocking",
      label: "blocking",
      count: blocking,
      loud: true,
      segment: false,
    },
    ...(oldest ? [{ id: "oldest", label: `oldest ${oldest.age}` }] : []),
  ];
  const rows = compact
    ? []
    : scoped
        .sort((a, b) => {
          const person =
            activeOrder === "person"
              ? format.compare(a.recipient.name, b.recipient.name) ||
                format.compare(a.recipient.id, b.recipient.id)
              : 0;
          return (
            compareOwner(a.recipient, b.recipient, reader.id) ||
            person ||
            b.ageMinutes - a.ageMinutes
          );
        })
        .slice(0, size === "M" ? 5 : 8);

  const empty = {
    kind: "empty",
    content: <EmptyWaitingOnPeople />,
  } as const;
  const frameState =
    state?.kind === "empty"
      ? { ...empty, ...state }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : (!state || state.kind === "ready") && !total
          ? empty
          : state;

  return (
    <WidgetFrame
      {...frameProps}
      title={title}
      icon={Users}
      size={size}
      state={frameState}
      cardClassName={cx(styles.card, cardClassName)}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: orders,
          onChange: (value) => {
            const next = orders.find((item) => item.value === value)?.value;
            if (!next) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
      seeAll={
        seeAll && total > 0
          ? { ...seeAll, label: `See all ${number.format(total)}` }
          : undefined
      }
    >
      <div className={styles.body} data-size={size}>
        <div className={styles.summary}>
          {!phone && (
            <p className={styles.lead} dir="auto">
              {number.format(total)} {total === 1 ? "waits" : "wait"} on people
              {space && ` in ${space.name}`}.
            </p>
          )}
          <CountStrip
            className={styles.counts}
            name={title}
            items={items}
            variant={phone ? "words" : "thin"}
          />
        </div>
        {!compact && total > 0 && (
          <>
            <RecipientCounts people={recipients} readerId={reader.id} />
            <div className={styles.results}>
              <ul
                className={styles.rows}
                aria-label="Open requests"
                role="list"
              >
                {rows.map((record) => (
                  <WaitingPersonRow
                    key={record.id}
                    record={record}
                    reader={reader}
                    action={
                      audience === "editor" &&
                      record.recipient.id === reader.id &&
                      record.canAct
                        ? record.kind === "Question"
                          ? onAnswer
                          : onOpen
                        : undefined
                    }
                  />
                ))}
              </ul>
              {size === "L" && oldest && (
                <RequestAges
                  ages={scoped.map(({ ageMinutes }) => ageMinutes)}
                  oldest={oldest.age}
                />
              )}
            </div>
          </>
        )}
      </div>
    </WidgetFrame>
  );
}
