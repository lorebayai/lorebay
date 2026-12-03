"use client";

import { Inbox } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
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
import { Button } from "../../../primitives/button";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { RequestRow, type RequestRowData } from "../../requests/request-row";
import {
  HeldAnswer,
  QuestionActions,
  holdAnswer,
  holdMilliseconds,
  type Held,
  type AnswerChoice,
} from "./waiting-on-you-answer";
import styles from "./waiting-on-you.module.css";

const verbs = {
  Question: "answer",
  Approval: "approve",
  Review: "review",
  "Goal decision": "decide",
} as const;

type Kind = keyof typeof verbs;
type Verb = (typeof verbs)[Kind];
type Space = { id: string; name: string };

export type WaitingOnYouOrder = "blocking" | "oldest" | "space" | "kind";

export type WaitingOnYouRecord = {
  id: string;
  space: Space;
  /** Nonnegative age in minutes, used for ordering and finding the oldest request. */
  ageMinutes: number;
} & (
  | {
      request: Omit<RequestRowData, "space" | "kind"> & { kind: "Question" };
      options: readonly { id: string; label: string }[];
    }
  | {
      request: Omit<RequestRowData, "space" | "kind"> & {
        kind: Exclude<Kind, "Question">;
      };
      options?: never;
    }
);

export type WaitingOnYouAnswer = { requestId: string } & (
  | { kind: "option"; optionId: string; text: string }
  | { kind: "custom"; text: string }
);

export type WaitingOnYouCount = {
  space: Space;
  kind: Kind;
  count: number;
  blocking?: number;
  oldest?: { label: string; minutes: number };
};

type Destination =
  | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
  | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;

export type WaitingOnYouProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "seeAll" | "loadingPlaceholder"
> & {
  /** The reader's waiting requests. First Space occurrence orders the breakdown. */
  records: readonly WaitingOnYouRecord[];
  /** Counts for additional requests available in Inbox, beyond the supplied rows. */
  additionalCounts?: readonly WaitingOnYouCount[];
  /** Saved Space IDs for results, independent of the frame's scope controls. */
  scopeIds?: readonly string[];
  order?: WaitingOnYouOrder;
  defaultOrder?: WaitingOnYouOrder;
  onOrderChange?: (order: WaitingOnYouOrder) => void;
  onOpen?: (record: WaitingOnYouRecord) => void;
  /** Records written answers immediately and choices after the ten-second Undo window. */
  onAnswer?: (answer: WaitingOnYouAnswer) => void;
  seeAll?: Destination;
};

const orders: readonly { value: WaitingOnYouOrder; label: string }[] = [
  { value: "blocking", label: "Blocking first" },
  { value: "oldest", label: "Oldest waiting" },
  { value: "space", label: "By space" },
  { value: "kind", label: "By kind" },
];
const kinds = Object.keys(verbs) as Kind[];
const limits = { S: 3, M: 5, L: 8, phone: 1 };
const formatter = new Intl.NumberFormat("en-US");

type Progress =
  | { state: "held"; held: Held }
  | {
      state: "resolved";
      outgoing?: { record: WaitingOnYouRecord; held: Held; position: number };
    };

function summarize(counts: readonly WaitingOnYouCount[]) {
  const byVerb: Record<Verb, number> = {
    answer: 0,
    approve: 0,
    review: 0,
    decide: 0,
  };
  let total = 0;
  let blocking = 0;
  let oldest: WaitingOnYouCount["oldest"];
  for (const count of counts) {
    total += count.count;
    byVerb[verbs[count.kind]] += count.count;
    blocking += count.blocking ?? 0;
    if (
      count.oldest &&
      (oldest == null || count.oldest.minutes > oldest.minutes)
    ) {
      oldest = count.oldest;
    }
  }
  return { byVerb, total, blocking, oldest };
}

function countRecords(records: readonly WaitingOnYouRecord[]) {
  return records.map(({ space, request, ageMinutes }) => ({
    space,
    kind: request.kind,
    count: 1,
    blocking: Number(request.blocking ?? false),
    oldest: { label: request.age, minutes: ageMinutes },
  }));
}

function compareRecords(
  a: WaitingOnYouRecord,
  b: WaitingOnYouRecord,
  order: WaitingOnYouOrder,
) {
  const blocking =
    Number(b.request.blocking ?? false) - Number(a.request.blocking ?? false);
  if (blocking) return blocking;
  switch (order) {
    case "oldest":
      return b.ageMinutes - a.ageMinutes;
    case "space":
      return a.space.name.localeCompare(b.space.name);
    case "kind":
      return kinds.indexOf(a.request.kind) - kinds.indexOf(b.request.kind);
    default:
      return 0;
  }
}

function matches(record: WaitingOnYouRecord, filter: string | null) {
  return (
    filter == null ||
    (filter === "blocking"
      ? Boolean(record.request.blocking)
      : verbs[record.request.kind] === filter)
  );
}

function SpaceBreakdown({
  spaces,
  counts,
}: {
  spaces: readonly Space[];
  counts: readonly WaitingOnYouCount[];
}) {
  const bySpace = new Map(
    spaces.map((space) => [
      space.id,
      { space, counts: [] as WaitingOnYouCount[] },
    ]),
  );
  for (const count of counts) {
    const existing = bySpace.get(count.space.id);
    if (existing) existing.counts.push(count);
    else bySpace.set(count.space.id, { space: count.space, counts: [count] });
  }

  const rows: BarListRow[] = [];
  let top: { label: string; count: number } | undefined;
  let total = 0;
  for (const { space, counts: spaceCounts } of bySpace.values()) {
    const count = summarize(spaceCounts);
    total += count.total;
    if (!count.total) continue;
    if (!top || count.total > top.count)
      top = { label: space.name, count: count.total };
    rows.push({
      id: space.id,
      label: space.name,
      sublabel: count.blocking
        ? `· ${formatter.format(count.blocking)} blocking`
        : undefined,
      value: count.total,
      segments: Object.entries(count.byVerb).flatMap(([verb, value]) =>
        value ? [{ id: verb, label: `to ${verb}`, value }] : [],
      ),
    });
  }
  if (!top) return null;

  const name = "Waiting on you, by space";
  return (
    <Figure
      name={name}
      takeaway={`${formatter.format(top.count)} of ${formatter.format(total)} are in ${top.label}.`}
      table={barListTable(rows, {
        caption: name,
        rowColumn: "Space",
        valueColumn: "Requests",
      })}
    >
      <BarList name="Waiting on you by space" rows={rows} />
    </Figure>
  );
}

type FocusTarget =
  | { kind: "undo"; row: HTMLElement }
  | { kind: "choice"; row: HTMLElement; optionId: string }
  | { kind: "recover" };

const actionSelector = "button:not(:disabled):not([aria-disabled='true'])";
const rowSelector = "[data-waiting-request]";

function foldDuration(row: HTMLElement | undefined) {
  if (!row) return 0;
  const duration = getComputedStyle(row).transitionDuration.split(",")[0];
  if (!duration) return 0;
  return Number.parseFloat(duration) * (duration.endsWith("ms") ? 1 : 1000);
}

export function WaitingOnYou({
  records,
  additionalCounts = [],
  scopeIds,
  size = "M",
  state,
  order,
  defaultOrder = "blocking",
  onOrderChange,
  onOpen,
  onAnswer,
  seeAll,
  menu,
  cardClassName,
  ...frameProps
}: WaitingOnYouProps) {
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const [filter, setFilter] = useState<string | null>(null);
  const [progress, setProgress] = useState<ReadonlyMap<string, Progress>>(
    new Map(),
  );
  const [announcement, setAnnouncement] = useState("");
  const timers = useRef(new Map<string, ReturnType<typeof setTimeout>>());
  const folds = useRef(new Map<string, ReturnType<typeof setTimeout>>());
  const recorded = useRef(new Set<string>());
  const surface = useRef<HTMLDivElement>(null);
  const focus = useRef<FocusTarget>(undefined);
  const commit = useRef(onAnswer);

  useLayoutEffect(() => {
    const pending = timers.current;
    const folding = folds.current;
    return () => {
      for (const timer of pending.values()) clearTimeout(timer);
      pending.clear();
      for (const timer of folding.values()) clearTimeout(timer);
      folding.clear();
    };
  }, []);

  const frameOrder = orders.find(({ value }) => value === menu?.order?.value);
  const activeOrder = order ?? frameOrder?.value ?? localOrder;
  const inScope = ({ space }: { space: Space }) =>
    !scopeIds?.length || scopeIds.includes(space.id);
  const scoped = records.filter(inScope);
  const remaining = scoped.filter(
    ({ id }) => progress.get(id)?.state !== "resolved",
  );
  const counts = [
    ...countRecords(remaining),
    ...additionalCounts.filter(inScope),
  ];
  const { byVerb, total, blocking, oldest } = summarize(counts);
  const isPhone = size === "phone";
  const small = size === "S";
  const matching = filter === "blocking" ? blocking : byVerb[filter as Verb];
  const activeFilter = !isPhone && matching ? filter : null;
  const filtered = scoped
    .filter((record) => matches(record, activeFilter))
    .sort((a, b) => compareRecords(a, b, activeOrder));
  const heldRows = filtered
    .filter(({ id }) => progress.get(id)?.state === "held")
    .slice(0, limits[size]);
  const readyRows = filtered
    .filter(({ id }) => !progress.has(id))
    .slice(0, limits[size] - heldRows.length);
  const outgoing = Array.from(progress.values())
    .flatMap((status) =>
      status.state === "resolved" &&
      status.outgoing &&
      inScope(status.outgoing.record) &&
      matches(status.outgoing.record, activeFilter)
        ? [status.outgoing]
        : [],
    )
    .sort((a, b) => a.position - b.position);
  const visible = new Set([...heldRows, ...readyRows].map(({ id }) => id));
  const rows = filtered.filter(({ id }) => visible.has(id));
  for (const { record, position } of outgoing) {
    rows.splice(position, 0, record);
  }
  const countItems: CountStripItem[] = [
    ...Object.entries(byVerb).map(([id, count]) => ({
      id,
      count,
      label: `to ${id}`,
      filter: !isPhone,
    })),
    {
      id: "blocking",
      count: blocking,
      label: "blocking",
      loud: true,
      segment: false,
      filter: !isPhone,
    },
    ...(oldest ? [{ id: "oldest", label: `oldest ${oldest.label}` }] : []),
  ];
  const empty = {
    kind: "empty",
    message: "Nothing is waiting on you",
  } as const;
  const frameState =
    state?.kind === "empty"
      ? { ...empty, ...state }
      : state?.kind === "loading"
        ? { shape: "rows" as const, ...state }
        : (!state || state.kind === "ready") && total === 0 && !outgoing.length
          ? empty
          : state;

  useLayoutEffect(() => {
    const target = focus.current;
    if (!target) return;
    focus.current = undefined;
    if (target.kind === "undo") {
      target.row
        .querySelector<HTMLElement>("[data-undo-answer] button")
        ?.focus({ preventScroll: true });
      return;
    }
    if (target.kind === "choice" && target.row.isConnected) {
      const action = Array.from(
        target.row.querySelectorAll<HTMLElement>("[data-choice-id]"),
      ).find((button) => button.dataset.choiceId === target.optionId);
      if (
        action &&
        !action.closest("[inert], [hidden]") &&
        !action.matches(":disabled")
      ) {
        action.focus({ preventScroll: true });
        return;
      }
    }
    const host = surface.current;
    const next =
      Array.from(
        host?.querySelectorAll<HTMLElement>(
          "[data-waiting-request]:not([data-collapsed]) :is([data-choice-id], [data-own-answer], [data-open-request], [data-undo-answer] button)",
        ) ?? [],
      ).find(
        (action) =>
          action.matches(actionSelector) &&
          !action.closest("[inert], [hidden]"),
      ) ??
      host?.querySelector<HTMLElement>(
        `[data-waiting-counts] ${actionSelector}`,
      ) ??
      host?.querySelector<HTMLElement>("a:not([inert])") ??
      host?.querySelector<HTMLElement>("h2, h3, h4, h5, h6");
    next?.focus({ preventScroll: true });
  });

  useLayoutEffect(() => {
    commit.current = onAnswer;
    const pending = timers.current;
    if (onAnswer || !pending.size) return;
    const host = surface.current;
    const row =
      host?.ownerDocument.activeElement?.closest<HTMLElement>(rowSelector);
    if (
      row?.dataset.waitingRequest &&
      host?.contains(row) &&
      pending.has(row.dataset.waitingRequest)
    ) {
      focus.current = { kind: "recover" };
    }
    for (const timer of pending.values()) clearTimeout(timer);
    pending.clear();
    setProgress(
      (current) =>
        new Map(
          Array.from(current).filter(
            ([, status]) => status.state === "resolved",
          ),
        ),
    );
    setAnnouncement("Answer canceled.");
  }, [onAnswer]);

  function start(
    record: WaitingOnYouRecord,
    choice: AnswerChoice,
    source: HTMLElement,
  ) {
    const row = source.closest<HTMLElement>(rowSelector);
    const deliver = commit.current;
    if (
      !row ||
      !deliver ||
      timers.current.has(record.id) ||
      recorded.current.has(record.id)
    )
      return;

    const answer = { ...choice, requestId: record.id };
    if (answer.kind === "custom") {
      recorded.current.add(record.id);
      if (row.contains(row.ownerDocument.activeElement)) {
        focus.current = { kind: "recover" };
      }
      setProgress((current) =>
        new Map(current).set(record.id, { state: "resolved" }),
      );
      setAnnouncement("Answer recorded.");
      deliver(answer);
      return;
    }

    const held = holdAnswer(answer);
    focus.current = { kind: "undo", row };
    setProgress((current) =>
      new Map(current).set(record.id, { state: "held", held }),
    );
    // The held row announces the answer itself; clearing lets a repeated Undo announce again.
    setAnnouncement("");

    const id = record.id;
    const timer = setTimeout(() => {
      const deliver = commit.current;
      if (!deliver || timers.current.get(id) !== timer) return;
      timers.current.delete(id);
      recorded.current.add(id);
      const host = surface.current;
      const renderedRows = Array.from(
        host?.querySelectorAll<HTMLElement>(rowSelector) ?? [],
      );
      const position = renderedRows.findIndex(
        (element) => element.dataset.waitingRequest === id,
      );
      const currentRow = renderedRows[position];
      if (currentRow?.contains(currentRow.ownerDocument.activeElement)) {
        focus.current = { kind: "recover" };
      }
      const duration = foldDuration(currentRow);
      setProgress((current) =>
        new Map(current).set(id, {
          state: "resolved",
          outgoing: duration > 0 ? { record, held, position } : undefined,
        }),
      );
      if (duration > 0) {
        // Finish even if a scope or motion change prevents transitionend.
        folds.current.set(
          id,
          setTimeout(() => {
            finishFold(id);
          }, duration + 50),
        );
      }
      deliver(answer);
    }, holdMilliseconds);
    timers.current.set(id, timer);
  }

  function finishFold(id: string) {
    const timer = folds.current.get(id);
    if (timer === undefined) return;
    clearTimeout(timer);
    folds.current.delete(id);
    setProgress((current) => new Map(current).set(id, { state: "resolved" }));
  }

  function undo(held: Held, source: HTMLElement) {
    const { answer } = held;
    const timer = timers.current.get(answer.requestId);
    if (timer === undefined) return;
    clearTimeout(timer);
    timers.current.delete(answer.requestId);

    const row = source.closest<HTMLElement>(rowSelector);
    if (row) focus.current = { kind: "choice", row, optionId: answer.optionId };
    setProgress((current) => {
      const next = new Map(current);
      next.delete(answer.requestId);
      return next;
    });
    setAnnouncement(
      `Answer undone. ${formatter.format(total)} ${total === 1 ? "waits" : "wait"} on you.`,
    );
  }

  const body = (
    <div className={styles.body} data-size={size}>
      <div className={styles.main}>
        <div className={styles.summary}>
          <p className={styles.lead}>
            {total > 99 ? "99+" : formatter.format(total)}{" "}
            {total === 1 ? "waits" : "wait"} on you.
          </p>
          <CountStrip
            data-waiting-counts=""
            name="Waiting on you by action"
            items={countItems}
            selectedKey={activeFilter}
            onSelectionChange={setFilter}
          />
        </div>
        <div className={styles.rows}>
          {rows.map((record) => {
            const status = progress.get(record.id);
            const collapsed = status?.state === "resolved";
            const held =
              status?.state === "held" ? status.held : status?.outgoing?.held;
            const { request, space } = record;

            return (
              <RequestRow
                key={record.id}
                data-waiting-request={record.id}
                request={{
                  ...request,
                  space: space.name,
                  asker: small ? undefined : request.asker,
                }}
                result={
                  held && (
                    <HeldAnswer
                      held={held}
                      undo={(source) => {
                        undo(held, source);
                      }}
                    />
                  )
                }
                collapsed={collapsed}
                onTransitionEnd={(event) => {
                  if (
                    collapsed &&
                    event.target === event.currentTarget &&
                    event.propertyName === "grid-template-rows"
                  ) {
                    finishFold(record.id);
                  }
                }}
                compact
                actions={(disabled) =>
                  small ? undefined : record.options && onAnswer ? (
                    <QuestionActions
                      options={record.options}
                      asker={request.asker?.name}
                      disabled={disabled}
                      onChoose={(choice, source) => {
                        start(record, choice, source);
                      }}
                    />
                  ) : request.kind !== "Question" && onOpen ? (
                    <div className={styles.choices}>
                      <Button
                        className={styles.open}
                        data-open-request=""
                        onClick={() => {
                          onOpen(record);
                        }}
                      >
                        Open
                      </Button>
                    </div>
                  ) : undefined
                }
              />
            );
          })}
        </div>
      </div>
      {size === "L" && (
        <SpaceBreakdown
          spaces={scoped.map(({ space }) => space)}
          counts={counts}
        />
      )}
    </div>
  );

  return (
    <div className={styles.surface} ref={surface}>
      <WidgetFrame
        {...frameProps}
        title="Waiting on you"
        icon={Inbox}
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
            ? { ...seeAll, label: "See all in Inbox" }
            : undefined
        }
      >
        {body}
      </WidgetFrame>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </div>
  );
}
