"use client";

import { useTranslations } from "#translator";
import { Send } from "lucide-react";
import { useState } from "react";
import type { Translate } from "../../../../messages";
import { useFormats, type Formats } from "../../../format";
import {
  BarList,
  barListTable,
  type BarListRow,
} from "../../../patterns/bar-list";
import { CountStrip, type CountStripItem } from "../../../patterns/count-strip";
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
import { Tile } from "../../../primitives/tile";
import { cx } from "../../../styles/cx";
import { HarnessLogo } from "../../agents/harness-logo";
import type { ActorIdentity } from "../../shared/actor-mark";
import { personFirstName, personInitials } from "../../shared/person-initials";
import { StatusLabel } from "../../shared/status-label";
import styles from "./asked-by-you.module.css";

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
const orderValues = ["oldest-first", "person"] as const;

function verbLabel(t: Translate, verb: Verb) {
  switch (verb) {
    case "answer":
      return t("ui.agentWidgets.askedByYou.toAnswer");
    case "approve":
      return t("ui.agentWidgets.askedByYou.toApprove");
    case "review":
      return t("ui.agentWidgets.askedByYou.toReview");
    case "decide":
      return t("ui.agentWidgets.askedByYou.toDecide");
  }
}

function requestKindLabel(t: Translate, kind: AskedByYouRecord["kind"]) {
  switch (kind) {
    case "Question":
      return t("ui.agentWidgets.askedByYou.kindQuestion");
    case "Blocked goal":
      return t("ui.agentWidgets.askedByYou.kindBlockedGoal");
    case "Approval":
      return t("ui.agentWidgets.askedByYou.kindApproval");
    case "Review":
      return t("ui.agentWidgets.askedByYou.kindReview");
    case "Result":
      return t("ui.agentWidgets.askedByYou.kindResult");
    case "Proposal":
      return t("ui.agentWidgets.askedByYou.kindProposal");
    case "Goal decision":
      return t("ui.agentWidgets.askedByYou.kindGoalDecision");
    case "Achievement":
      return t("ui.agentWidgets.askedByYou.kindAchievement");
    case "Ownership":
      return t("ui.agentWidgets.askedByYou.kindOwnership");
  }
}

type Person = Extract<ActorIdentity, { kind: "person" }> & { id: string };
type Agent = Extract<ActorIdentity, { kind: "agent" }> & {
  id: string;
  sponsorId: string;
  harness?: string;
};
type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type AskedByYouOrder = (typeof orderValues)[number];

export type AskedByYouRecord = {
  id: string;
  space: { id: string; name: string };
  asker: Person | Agent;
  recipient: Person;
  kind: keyof typeof verbs;
  question: string;
  age: string;
  /** Nonnegative minutes elapsed at the widget's reporting time. */
  ageMinutes: number;
  target?: { label: string; key?: string };
};

export type AskedByYouProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "seeAll" | "loadingPlaceholder"
> & {
  /** Open requests visible to the reader, before applying asker and Space filters. */
  records: readonly AskedByYouRecord[];
  reader: Pick<Person, "id">;
  /** Saved Space IDs for the results, independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  order?: AskedByYouOrder;
  defaultOrder?: AskedByYouOrder;
  onOrderChange?: (order: AskedByYouOrder) => void;
  seeAll?: Destination;
};

type Verb = (typeof verbs)[keyof typeof verbs];
type Counts = Record<Verb, number>;
type Recipient = {
  person: Person;
  total: number;
  counts: Counts;
  oldest: AskedByYouRecord;
};

function verbCounts(): Counts {
  return { answer: 0, approve: 0, review: 0, decide: 0 };
}

function firstName(name: string) {
  return personFirstName(name);
}

function summarize(records: readonly AskedByYouRecord[], format: Formats) {
  const counts = verbCounts();
  const groups = new Map<string, Recipient>();
  let oldest: AskedByYouRecord | undefined;

  for (const record of records) {
    const verb = verbs[record.kind];
    counts[verb] += 1;
    if (!oldest || record.ageMinutes > oldest.ageMinutes) oldest = record;

    const { recipient } = record;
    let group = groups.get(recipient.id);
    if (!group) {
      group = {
        person: recipient,
        total: 0,
        counts: verbCounts(),
        oldest: record,
      };
      groups.set(recipient.id, group);
    }
    group.total += 1;
    group.counts[verb] += 1;
    if (record.ageMinutes > group.oldest.ageMinutes) group.oldest = record;
  }

  const people = [...groups.values()].sort(({ person: a }, { person: b }) =>
    comparePeople(a, b, format),
  );
  return { counts, people, oldest };
}

function comparePeople(a: Person, b: Person, format: Formats) {
  return format.compare(a.name, b.name) || format.compare(a.id, b.id);
}

function PersonFace({ person }: { person: Person }) {
  return (
    <Avatar
      aria-hidden="true"
      size="sm"
      variant={person.state === "removed" ? "pale" : undefined}
    >
      {person.src && !person.state && <AvatarImage src={person.src} alt="" />}
      <AvatarFallback>
        {(person.initials ?? personInitials(person.name, 1)).toUpperCase()}
      </AvatarFallback>
    </Avatar>
  );
}

function RecipientCounts({ people }: { people: readonly Recipient[] }) {
  const t = useTranslations();
  const format = useFormats();
  return (
    <ul
      className={styles.faces}
      role="list"
      aria-label={t("ui.agentWidgets.askedByYou.byRecipientLabel")}
    >
      {people.map(({ person, total }) => (
        <li key={person.id}>
          <PersonFace person={person} />
          <b title={person.name}>{firstName(person.name)}</b>
          <span>{format.number(total)}</span>
        </li>
      ))}
    </ul>
  );
}

function RequestRow({ record }: { record: AskedByYouRecord }) {
  const t = useTranslations();
  const { asker, recipient, kind, space, target, question, age } = record;

  return (
    <li className={styles.row} data-request-id={record.id}>
      {asker.kind === "agent" ? (
        <Tile
          aria-hidden="true"
          size="sm"
          letter={asker.letter ?? personInitials(asker.name, 1)}
          tone={asker.tone}
        />
      ) : (
        <PersonFace person={asker} />
      )}
      <div className={styles.rowBody}>
        <p className={styles.meta}>
          <span>
            {asker.kind === "person" ? (
              <b>{t("ui.agentWidgets.askedByYou.you")}</b>
            ) : (
              t.rich("ui.agentWidgets.askedByYou.agentForYou", {
                name: asker.name,
                b: (chunks) => (
                  <b>
                    <bdi>{chunks}</bdi>
                  </b>
                ),
                logo: () =>
                  asker.harness ? (
                    <>
                      {" "}
                      <HarnessLogo
                        harness={asker.harness}
                        namedBy={asker.name}
                        presentation="nested"
                      />
                    </>
                  ) : null,
              })
            )}
          </span>
          <span>{requestKindLabel(t, kind)}</span>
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
          <span>{space.name}</span>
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
        title={recipient.name}
      />
      <span className={styles.age}>
        <bdi>{age}</bdi>
      </span>
    </li>
  );
}

function ByPersonFigure({ people }: { people: readonly Recipient[] }) {
  const t = useTranslations();
  const name = t("ui.agentWidgets.askedByYou.byPersonFigureName");
  const rows: BarListRow[] = people.map(
    ({ person, counts, oldest, total }) => ({
      id: person.id,
      label: person.name,
      sublabel: t("ui.agentWidgets.askedByYou.oldestSublabel", {
        age: oldest.age,
      }),
      value: total,
      segments: (Object.entries(counts) as [Verb, number][])
        .filter(([, value]) => value > 0)
        .map(([id, value]) => ({ id, label: verbLabel(t, id), value })),
    }),
  );
  const table = barListTable(t, rows, {
    caption: name,
    rowColumn: t("ui.agentWidgets.askedByYou.personColumn"),
    valueColumn: t("ui.agentWidgets.askedByYou.requestsColumn"),
  });

  return (
    <Figure
      name={name}
      takeaway={t("ui.agentWidgets.askedByYou.waitingOnPeople", {
        count: people.length,
      })}
      table={table}
    >
      <BarList
        name={t("ui.agentWidgets.askedByYou.byPersonChartName")}
        rows={rows}
      />
    </Figure>
  );
}

export function AskedByYou({
  records,
  reader,
  scopeIds,
  size = "M",
  state,
  order,
  defaultOrder = "oldest-first",
  onOrderChange,
  seeAll,
  menu,
  cardClassName,
  ...frameProps
}: AskedByYouProps) {
  const t = useTranslations();
  const format = useFormats();
  const title = t("ui.agentWidgets.askedByYou.title");
  const orders = [
    {
      value: orderValues[0],
      label: t("ui.agentWidgets.askedByYou.orderOldestFirst"),
    },
    {
      value: orderValues[1],
      label: t("ui.agentWidgets.askedByYou.orderPerson"),
    },
  ] as const;
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const frameOrder = orders.find(({ value }) => value === menu?.order?.value);
  const activeOrder = frameOrder?.value ?? order ?? localOrder;

  const scoped = records.filter(
    ({ asker, recipient, space }) =>
      recipient.id !== reader.id &&
      (asker.kind === "agent" ? asker.sponsorId : asker.id) === reader.id &&
      (!scopeIds?.length || scopeIds.includes(space.id)),
  );
  const { counts, people, oldest } = summarize(scoped, format);
  const total = scoped.length;
  const phone = size === "phone";
  const showRows = size === "M" || size === "L";
  const items: CountStripItem[] = phone
    ? [
        {
          id: "waiting",
          label: t("ui.agentWidgets.askedByYou.waitingOnOthersStrip"),
          count: total,
          segment: false,
        },
      ]
    : (Object.entries(counts) as [Verb, number][]).map(([id, count]) => ({
        id,
        label: verbLabel(t, id),
        count,
      }));
  if (oldest)
    items.push({
      id: "oldest",
      label: t("ui.agentWidgets.askedByYou.oldestLabel", { age: oldest.age }),
    });

  const rows = showRows
    ? scoped
        .sort((a, b) => {
          const personOrder =
            activeOrder === "person"
              ? comparePeople(a.recipient, b.recipient, format)
              : 0;
          return personOrder || b.ageMinutes - a.ageMinutes;
        })
        .slice(0, size === "M" ? 5 : 8)
    : [];

  const empty = {
    kind: "empty",
    message: t("ui.agentWidgets.askedByYou.empty"),
  } as const;
  const frameState =
    state?.kind === "empty"
      ? { ...empty, ...state }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : (!state || state.kind === "ready") && !total
          ? empty
          : state;
  const content = total > 0 && (
    <div className={styles.body} data-size={size}>
      <div className={styles.main}>
        <div className={styles.summary}>
          {!phone && (
            <p className={styles.lead} dir="auto">
              {t("ui.agentWidgets.askedByYou.leadWaiting", { count: total })}
            </p>
          )}
          <CountStrip
            className={styles.counts}
            name={title}
            items={items}
            variant={phone ? "words" : "thin"}
          />
          {!phone && <RecipientCounts people={people} />}
        </div>
        {showRows && (
          <ul
            className={styles.rows}
            aria-label={t("ui.agentWidgets.askedByYou.openRequestsLabel")}
            role="list"
          >
            {rows.map((record) => (
              <RequestRow key={record.id} record={record} />
            ))}
          </ul>
        )}
      </div>
      {size === "L" && <ByPersonFigure people={people} />}
    </div>
  );

  return (
    <WidgetFrame
      {...frameProps}
      title={title}
      icon={Send}
      size={size}
      state={frameState}
      cardClassName={cx(styles.card, cardClassName)}
      loadingPlaceholder={size !== "S" ? content || undefined : undefined}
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
          ? { ...seeAll, label: t("ui.agentWidgets.askedByYou.seeAll") }
          : undefined
      }
    >
      {content}
    </WidgetFrame>
  );
}
