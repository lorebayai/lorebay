"use client";

import {
  ChevronRight,
  Ellipsis,
  Inbox as InboxIcon,
  MessageSquare,
  RotateCcw,
} from "lucide-react";
import {
  useCallback,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import { Seal } from "../../../brand/seal";
import { Icon } from "../../../icon";
import { SidePanel } from "../../../patterns/side-panel";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { IconButton } from "../../../primitives/icon-button";
import { Tile } from "../../../primitives/tile";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { StatusLabel, type StatusLabelValue } from "../../shared/status-label";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { AnswerCard } from "../answer-card";
import { frames } from "../answer-card/answer-card.fixtures";
import { AnswerOptions, type AnswerPick } from "../answer-options";
import {
  RequestChip,
  RequestVerbCounts,
  type RequestVerb,
} from "../request-chip";
import countStyles from "../request-chip/request-chip-stories.module.css";
import { RequestRow } from "./request-row";
import { RequestRowHeld } from "./request-row-held";
import {
  answerOptionsFor,
  ownAnswer,
  storyRequest,
  type StoryRequest,
} from "./request-row.fixtures";
import styles from "./request-row-stories.module.css";

const holdMs = 10_000;
const worstCounts = { answer: 100, approve: 12, review: 0, decide: 1 };

type Decision = {
  verb: string;
  detail: string;
  status: StatusLabelValue;
  source: "row" | "panel";
  option?: string;
  pointer?: boolean;
};

type Progress = {
  decision: Decision;
  until: number;
  paused?: boolean;
  state: "held" | "resolved";
};

function scheduleDeadline(deadline: number, settle: () => void) {
  let timer: number;
  let cancelled = false;
  function waitForDeadline() {
    if (cancelled) return;
    const remaining = deadline - Date.now();
    if (remaining <= 0) settle();
    else timer = window.setTimeout(waitForDeadline, Math.ceil(remaining));
  }
  waitForDeadline();
  return () => {
    cancelled = true;
    window.clearTimeout(timer);
  };
}

function answer(text: string, source: Decision["source"]): Decision {
  return {
    verb: "Answered",
    detail: text,
    status: { object: "request", state: "answered" },
    source,
  };
}

type CountMotion = { sequence: number; pointer: boolean };
const noCountMotion = { sequence: 0, pointer: false };

function nextCountMotion(current: CountMotion, pointer: boolean): CountMotion {
  return { sequence: current.sequence + 1, pointer };
}

function CountTick({
  motion,
  children,
}: {
  motion: CountMotion;
  children: ReactNode;
}) {
  return (
    <span
      key={motion.sequence}
      className={motion.pointer ? styles.countTick : undefined}
    >
      {children}
    </span>
  );
}

function focusOption(host: HTMLElement | null | undefined, option?: string) {
  const choices = Array.from(
    host?.querySelectorAll<HTMLButtonElement>(
      "button[data-answer-option]:not(:disabled):not([aria-disabled='true'])",
    ) ?? [],
  );
  const target =
    choices.find((choice) => choice.dataset.answerOption === option) ??
    choices[0] ??
    host?.querySelector<HTMLElement>("[data-request-open]");
  target?.focus({ preventScroll: true });
}

function fromPick(pick: AnswerPick, source: Decision["source"]): Decision {
  const { option, text, keyboard } = pick;
  const decision = option.outcome
    ? {
        verb: option.outcome.verb,
        status: option.outcome.status,
        detail: [option.outcome.subject, text && `“${text}”`]
          .filter(Boolean)
          .join(" · "),
        source,
      }
    : answer(text ? `“${text}”` : option.label, source);
  return { ...decision, option: option.id, pointer: !keyboard };
}

function recorded(decision: Decision) {
  return decision.status.state === "not-me"
    ? `${decision.detail} asks someone else · 10:24 AM`
    : `You ${decision.verb.toLowerCase()} ${decision.detail} · on the web · 10:24 AM`;
}

function recordedOutcome(progress: Progress | undefined) {
  return progress && recorded(progress.decision);
}

function Outcome({
  status,
  children,
}: {
  status: StatusLabelValue;
  children?: ReactNode;
}) {
  return (
    <div className={styles.outcome}>
      <StatusLabel {...status} />
      {children}
    </div>
  );
}

function focusUndo(button: HTMLButtonElement | null) {
  button?.focus({ preventScroll: true });
}

function heldProps({ decision, until, paused }: Progress) {
  return { verb: decision.verb, detail: decision.detail, until, paused };
}

function RowAnswerOptions({
  request,
  placement,
  disabled,
  onPick,
}: {
  request: StoryRequest;
  placement: "home" | "inbox" | "phone" | "count";
  disabled?: boolean;
  onPick: (pick: AnswerPick) => void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const scope = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    scope.current = root.current?.closest("[data-request]") ?? null;
  }, []);
  const options = answerOptionsFor(request);
  return (
    <AnswerOptions
      ref={root}
      scopeRef={scope}
      className={styles.choices}
      data-placement={placement}
      data-long={
        options.some(({ label }) => label !== ownAnswer && label.length > 13) ||
        undefined
      }
      options={placement === "count" ? options.slice(0, 1) : options}
      asker={request.data.asker?.name}
      variant={placement === "phone" ? "stacked" : "inline"}
      disabled={disabled}
      onPick={onPick}
    />
  );
}

function requestCounts(requests: readonly StoryRequest[]) {
  const counts = { answer: 0, approve: 0, review: 0, decide: 0 };
  const verb: Record<StoryRequest["data"]["kind"], RequestVerb> = {
    Question: "answer",
    Approval: "approve",
    Review: "review",
    "Goal decision": "decide",
  };
  for (const { data } of requests) counts[verb[data.kind]]++;
  return counts;
}

function ageMinutes(age: string) {
  const [number, unit] = age.split(" ");
  return Number(number) * (unit === "d" ? 1440 : unit === "h" ? 60 : 1);
}

function homeClaim(waiting: readonly StoryRequest[]) {
  const count = waiting.length;
  const blocking = waiting.filter((request) => request.data.blocking).length;
  const approvals = waiting.filter(
    (request) => request.data.kind === "Approval",
  ).length;
  const [only] = waiting;
  if (count === 1 && only) {
    const kind = only.data.kind.toLowerCase();
    return only.data.blocking
      ? "It's blocking."
      : `It's ${kind === "approval" ? "an" : "a"} ${kind}.`;
  }
  if (blocking === 1) return "One is blocking.";
  if (blocking > 1) return `${String(blocking)} are blocking.`;
  if (approvals === count) return "All are approvals.";
  if (approvals === 1) return "One is an approval.";
  if (approvals > 1) return `${String(approvals)} are approvals.`;
  return "None are approvals.";
}

function DecisionCard({
  request,
  progress,
  undo,
  pick,
}: {
  request: StoryRequest;
  progress?: Progress;
  undo: (event: MouseEvent<HTMLElement>) => void;
  pick: (decision: Decision) => void;
}) {
  const { data } = request;
  const frame =
    data.kind === "Approval"
      ? frames.approval
      : data.kind === "Review"
        ? frames.review
        : data.kind === "Goal decision"
          ? frames.goal
          : frames.question;
  const options =
    data.kind === "Question"
      ? answerOptionsFor(request)
      : "answerOptions" in frame
        ? frame.answerOptions?.options
        : undefined;
  const card = {
    ...frame.request,
    id: request.id,
    question: data.question,
    age: data.age,
    space: data.space,
    target: data.target?.objectKey
      ? { ...data.target, objectKey: data.target.objectKey }
      : undefined,
    blocking: data.blocking,
    asker: {
      ...frame.request.asker,
      name: data.asker?.name ?? frame.request.asker.name,
      forName: data.asker?.forName,
      harness: data.asker?.harness
        ? {
            harness: data.asker.harness,
            provenance: data.asker.provenance ?? "verified",
          }
        : undefined,
    },
    ...(data.kind === "Question" && {
      why: request.why,
      meanwhile: data.meanwhile,
      fallback: request.fallback,
    }),
  };
  return (
    <AnswerCard
      request={card}
      answerOptions={
        options && {
          options,
          onPick: (choice) => {
            pick(fromPick(choice, "panel"));
          },
        }
      }
      decision={
        progress?.state === "held" ? (
          <RequestRowHeld
            {...heldProps(progress)}
            variant="line"
            undoRef={
              progress.decision.source === "panel" ? focusUndo : undefined
            }
            onUndo={undo}
          />
        ) : (
          progress && (
            <Outcome status={progress.decision.status}>
              {recorded(progress.decision)}
            </Outcome>
          )
        )
      }
    />
  );
}

const inboxItems = ["r2", "r1", "r3", "r4", "r6"].map(storyRequest);
const homeItems = inboxItems.slice(0, 3);
const phoneItems = ["r2", "r6", "r1", "r3", "r4"].map(storyRequest);
const student = storyRequest("r6");

export function RequestExamples({
  placement,
  records = placement === "home"
    ? homeItems
    : placement === "phone"
      ? phoneItems
      : inboxItems,
  compact = false,
  clear = false,
}: {
  placement: "home" | "inbox" | "phone" | "count";
  records?: readonly StoryRequest[];
  compact?: boolean;
  clear?: boolean;
}) {
  const [progress, setProgress] = useState<Record<string, Progress>>(
    (): Record<string, Progress> =>
      clear
        ? {
            r2: {
              decision: answer("Refund $640", "row"),
              until: 0,
              state: "resolved",
            },
            r1: {
              decision: {
                verb: "Approved",
                detail: "$1,240.00",
                status: { object: "request", state: "approved" },
                source: "panel",
              },
              until: 0,
              state: "resolved",
            },
            r3: {
              decision: {
                verb: "Accepted",
                detail: "the change",
                status: { object: "review", state: "accepted" },
                source: "panel",
              },
              until: 0,
              state: "resolved",
            },
          }
        : {},
  );
  const activeProgress = useRef(progress);
  const [panel, setPanel] = useState<StoryRequest>();
  const [showAll, setShowAll] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const [countMotion, setCountMotion] = useState(noCountMotion);
  const [resolvedMotion, setResolvedMotion] = useState(noCountMotion);
  const [lastUndone, setLastUndone] = useState<{
    id: string;
    entry: Progress;
    pointer: boolean;
  }>();
  const origin = useRef<HTMLElement>(null);
  const openedRow = useRef<string>(null);
  const content = useRef<HTMLDivElement>(null);
  const claim = useRef<HTMLParagraphElement>(null);
  const detail = useRef<HTMLDivElement>(null);
  const waiting = records.filter((record) => !progress[record.id]);
  const resolved = records.filter(
    ({ id }) => progress[id]?.state === "resolved",
  );
  const blocking = waiting.filter(({ data }) => data.blocking).length;
  const oldest = waiting.reduce<string>(
    (age, { data }) =>
      ageMinutes(data.age) > ageMinutes(age) || !age ? data.age : age,
    "",
  );
  const isHome = placement === "home";
  const isPhone = placement === "phone";
  const isCount = placement === "count";

  useLayoutEffect(() => {
    if (!openedRow.current) return;
    const row = content.current?.querySelector<HTMLElement>(
      `[data-request="${openedRow.current}"]:not([data-collapsed])`,
    );
    // The drawer makes the whole list inert until it closes. Ignore only
    // inert layers inside the row when choosing its return target.
    origin.current =
      row?.querySelector<HTMLElement>(
        ":scope [data-held] button:not(:scope [inert] *)",
      ) ??
      row?.querySelector<HTMLElement>(
        ":scope [data-request-open]:not(:scope [inert] *)",
      ) ??
      claim.current;
  }, [panel, progress]);

  const updateProgress = useCallback(
    (
      update: (
        current: Record<string, Progress>,
      ) => Record<string, Progress> | undefined,
    ) => {
      const next = update(activeProgress.current);
      if (!next) return false;
      activeProgress.current = next;
      setProgress(next);
      return true;
    },
    [],
  );

  const settle = useCallback(
    (id: string, entry: Progress) => {
      if (entry.state !== "held") return;
      const updated = updateProgress((current) =>
        current[id] === entry
          ? { ...current, [id]: { ...entry, state: "resolved" } }
          : undefined,
      );
      if (!updated) return;
      const row = Array.from(
        content.current?.querySelectorAll<HTMLElement>("[data-request]") ?? [],
      ).find((element) => element.dataset.request === id);
      const hadRowFocus = row?.contains(document.activeElement);
      const hadPanelFocus =
        detail.current?.contains(document.activeElement) && panel?.id === id;
      if (hadRowFocus) {
        const next = content.current?.querySelector<HTMLElement>(
          "[data-request][data-waiting] :is([aria-keyshortcuts], [data-request-open]):not(:disabled)",
        );
        (next ?? claim.current)?.focus({ preventScroll: true });
      }
      if (hadPanelFocus) {
        const safeFocus = isPhone
          ? detail.current
          : detail.current
              ?.closest('[role="dialog"]')
              ?.querySelector<HTMLElement>(
                'button[aria-label="Close the panel"]',
              );
        safeFocus?.focus({ preventScroll: true });
      }
      setResolvedMotion((current) =>
        nextCountMotion(current, entry.decision.pointer === true),
      );
    },
    [isPhone, panel?.id, updateProgress],
  );

  const settleFromTimer = useEffectEvent(settle);

  useLayoutEffect(() => {
    const cancelTimers = Object.entries(progress).flatMap(([id, entry]) => {
      if (entry.state !== "held" || entry.paused) return [];
      return [
        scheduleDeadline(entry.until, () => {
          settleFromTimer(id, entry);
        }),
      ];
    });
    return () => {
      for (const cancel of cancelTimers) cancel();
    };
  }, [progress]);

  const hold = useCallback(
    (id: string, decision: Decision) => {
      const until = Date.now() + holdMs;
      const updated = updateProgress((current) =>
        current[id]
          ? undefined
          : { ...current, [id]: { decision, until, state: "held" } },
      );
      if (!updated) return;
      setCountMotion((current) =>
        nextCountMotion(current, decision.pointer === true),
      );
      setAnnouncement("");
    },
    [updateProgress],
  );

  const undo = useCallback(
    (
      id: string,
      entry: Progress | undefined,
      pointer: boolean,
      inPanel = false,
    ) => {
      if (entry?.state !== "held") return;
      if (!entry.paused && Date.now() >= entry.until) {
        settle(id, entry);
        return;
      }
      const updated = updateProgress((current) =>
        current[id] === entry
          ? Object.fromEntries(
              Object.entries(current).filter(([key]) => key !== id),
            )
          : undefined,
      );
      if (!updated) return;
      if (isHome || isCount) setLastUndone({ id, entry, pointer });
      setCountMotion((current) => nextCountMotion(current, pointer));
      setAnnouncement("Undone");
      requestAnimationFrame(() => {
        const host = inPanel
          ? detail.current
          : Array.from(
              content.current?.querySelectorAll<HTMLElement>(
                "[data-request]",
              ) ?? [],
            ).find((element) => element.dataset.request === id);
        if (entry.decision.status.state === "not-me") {
          host
            ?.querySelector<HTMLElement>("[data-not-me]")
            ?.focus({ preventScroll: true });
        } else {
          focusOption(
            host,
            inPanel || !isHome ? entry.decision.option : undefined,
          );
        }
      });
    },
    [isCount, isHome, settle, updateProgress],
  );

  const open = (request: StoryRequest, event: MouseEvent<HTMLElement>) => {
    origin.current = event.currentTarget;
    openedRow.current = request.id;
    setPanel(request);
  };

  function row(request: StoryRequest) {
    const current = progress[request.id];
    const held = current?.state === "held";
    const undone = lastUndone?.id === request.id ? lastUndone : undefined;
    const displayed =
      current ?? (isHome || isCount ? undone?.entry : undefined);
    function pickAnswer(pick: AnswerPick) {
      hold(request.id, fromPick(pick, "row"));
    }
    const choices = (disabled: boolean) => (
      <RowAnswerOptions
        request={request}
        placement={placement}
        disabled={disabled}
        onPick={pickAnswer}
      />
    );
    if (isCount) {
      const collapsed = current?.state === "resolved";
      return (
        <li
          key={request.id}
          className={countStyles.countItem}
          data-request={request.id}
          data-waiting={!current || undefined}
          data-collapsed={collapsed || undefined}
          data-held-row={current != null || undefined}
          data-open={panel?.id === request.id || undefined}
          data-animate={
            (current ? current.decision.pointer : undone?.pointer) || undefined
          }
          inert={collapsed || undefined}
          aria-hidden={collapsed || undefined}
        >
          <div className={countStyles.countLayers}>
            <div
              className={countStyles.countRow}
              inert={current != null || undefined}
            >
              <RequestChip
                kind={request.data.kind}
                blocking={request.data.blocking}
              />
              {request.data.kind === "Question" ? (
                <RowAnswerOptions
                  request={request}
                  placement={placement}
                  onPick={pickAnswer}
                />
              ) : (
                <Button
                  size="sm"
                  className={countStyles.action}
                  data-request-open
                  aria-haspopup="dialog"
                  aria-expanded={panel?.id === request.id}
                  onClick={(event) => {
                    open(request, event);
                  }}
                >
                  Open
                </Button>
              )}
              <p className={countStyles.countQuestion}>
                {request.data.question}
              </p>
            </div>
            <div
              className={countStyles.countResult}
              inert={!current || undefined}
            >
              {displayed && (
                <RequestRowHeld
                  {...heldProps(displayed)}
                  data-held
                  variant="row"
                  undoRef={
                    held && displayed.decision.source === "row"
                      ? focusUndo
                      : undefined
                  }
                  onUndo={(event) => {
                    undo(request.id, displayed, event.detail > 0);
                  }}
                />
              )}
            </div>
          </div>
        </li>
      );
    }
    return (
      <RequestRow
        key={request.id}
        render={<li />}
        variant={placement}
        request={request.data}
        compact={compact}
        collapsed={isHome && current?.state === "resolved"}
        showResult={isHome ? current != null : undefined}
        animateResult={
          isHome && (current ? current.decision.pointer : undone?.pointer)
        }
        data-request={request.id}
        data-waiting={!current || undefined}
        open={panel?.id === request.id}
        openPresentation={isPhone ? "push" : "dialog"}
        onOpen={
          (isHome || !current) &&
          (placement === "inbox" || request.data.kind !== "Question")
            ? (event) => {
                open(request, event);
              }
            : undefined
        }
        onNotMe={
          !current && placement === "inbox"
            ? (event) => {
                hold(request.id, {
                  verb: "Not me · back to",
                  detail: request.data.asker?.name ?? "",
                  status: { object: "request", state: "not-me" },
                  source: "row",
                  pointer: event.detail > 0,
                });
              }
            : undefined
        }
        actions={
          (isHome || !current) && request.data.kind === "Question"
            ? choices
            : undefined
        }
        result={
          displayed ? (
            held || isHome ? (
              <RequestRowHeld
                {...heldProps(displayed)}
                data-held
                variant={isHome ? "row" : "line"}
                size={placement === "inbox" ? "sm" : "md"}
                undoRef={
                  held && displayed.decision.source === "row"
                    ? focusUndo
                    : undefined
                }
                onUndo={(event) => {
                  undo(request.id, displayed, event.detail > 0);
                }}
              />
            ) : (
              <Outcome status={displayed.decision.status}>
                {recorded(displayed.decision)}
              </Outcome>
            )
          ) : undefined
        }
      />
    );
  }

  function list(items: readonly StoryRequest[]) {
    return (
      <ul role="list" className={styles.list} data-placement={placement}>
        {items.map(row)}
      </ul>
    );
  }

  function reset() {
    setPanel(undefined);
    updateProgress(() => ({}));
    setLastUndone(undefined);
    setCountMotion(noCountMotion);
    setResolvedMotion(noCountMotion);
    setAnnouncement("Demo reset");
  }

  let example: ReactNode;
  if (isHome) {
    example = (
      <Tray>
        <TrayHeader
          icon={InboxIcon}
          heading={<h2>Waiting on you</h2>}
          actions={
            !compact && (
              <IconButton
                icon={Ellipsis}
                label="Reset demo"
                size="sm"
                onClick={() => {
                  reset();
                }}
              />
            )
          }
        />
        <Card className={styles.homeCard}>
          {waiting.length > 0 ? (
            <p
              className={styles.claim}
              ref={claim}
              tabIndex={-1}
              aria-live="polite"
            >
              <CountTick motion={countMotion}>
                <strong>
                  {waiting.length} wait{waiting.length === 1 ? "s" : ""} on you.
                </strong>{" "}
                {homeClaim(waiting)}
              </CountTick>
            </p>
          ) : (
            <div className={styles.calm}>
              <div>
                <p
                  className={styles.claim}
                  ref={claim}
                  tabIndex={-1}
                  aria-live="polite"
                >
                  <strong>Nothing waits on you.</strong>
                </p>
                <p>New requests land here first.</p>
              </div>
              {!compact && <Seal className={styles.seal} pose="approved" />}
            </div>
          )}
          {list(records)}
          {resolved.length > 0 && (
            <details className={styles.resolved}>
              <summary>
                <Icon icon={ChevronRight} />
                <span>
                  Resolved ·{" "}
                  <b>
                    <CountTick motion={resolvedMotion}>
                      {resolved.length}
                    </CountTick>
                  </b>{" "}
                  today
                </span>
              </summary>
              <ul role="list">
                {resolved.map(({ id, data }) => (
                  <li key={id}>
                    {data.asker && (
                      <Tile
                        letter={data.asker.name.slice(0, 1)}
                        tone={data.asker.tone}
                        size="sm"
                      />
                    )}
                    <span>{recordedOutcome(progress[id])}</span>
                  </li>
                ))}
              </ul>
            </details>
          )}
        </Card>
      </Tray>
    );
  } else if (isPhone) {
    const visible = showAll ? records : records.slice(0, 3);
    example = (
      <section className={styles.phoneList} aria-label="Inbox">
        <div>
          <p className={styles.group} ref={claim} tabIndex={-1}>
            Blocking · {blocking}
          </p>
          {list(visible.filter(({ data }) => data.blocking))}
        </div>
        <div>
          <p className={styles.group}>
            Other requests · {waiting.length - blocking}
          </p>
          {list(visible.filter(({ data }) => !data.blocking))}
        </div>
        {!showAll && (
          <Button
            className={styles.textAction}
            variant="ghost"
            onClick={() => {
              setShowAll(true);
            }}
          >
            See 2 more
          </Button>
        )}
      </section>
    );
  } else if (isCount) {
    example = (
      <>
        <div className={countStyles.countHead}>
          <p role="status" aria-atomic="true" ref={claim} tabIndex={-1}>
            {waiting.length ? (
              <span
                key={countMotion.sequence}
                className={countMotion.pointer ? countStyles.pulse : undefined}
              >
                <strong>{waiting.length}</strong> waiting on you · {blocking}{" "}
                blocking · oldest {oldest}
              </span>
            ) : (
              "Nothing waits on you"
            )}
          </p>
          <Button
            variant="ghost"
            size="sm"
            className={countStyles.resetAction}
            leadingIcon={RotateCcw}
            onClick={reset}
          >
            Reset
          </Button>
        </div>
        {waiting.length > 0 && (
          <RequestVerbCounts counts={requestCounts(waiting)} />
        )}
        <ul className={countStyles.countList} role="list">
          {records.map(row)}
        </ul>
        <div className={countStyles.worst}>
          <p className={countStyles.caption}>Worst case</p>
          <RequestVerbCounts counts={worstCounts} />
        </div>
      </>
    );
  } else {
    example = (
      <Tray>
        <TrayHeader
          icon={InboxIcon}
          heading={<h2>Inbox · Waiting on you</h2>}
        />
        <Card className={styles.inboxCard}>
          <div className={styles.inboxHead}>
            <p ref={claim} tabIndex={-1} aria-live="polite">
              {waiting.length ? (
                <CountTick motion={countMotion}>
                  <strong>{waiting.length}</strong> waiting on you · {blocking}{" "}
                  blocking · oldest {oldest}
                </CountTick>
              ) : (
                "Nothing waits on you"
              )}
            </p>
            {waiting.length > 0 && (
              <RequestVerbCounts counts={requestCounts(waiting)} />
            )}
          </div>
          <div>
            <p className={styles.group}>Blocking · {blocking}</p>
            {list(records.filter(({ data }) => data.blocking))}
          </div>
          <div>
            <p className={styles.group}>
              Other requests · {waiting.length - blocking}
            </p>
            {list(records.filter(({ data }) => !data.blocking))}
          </div>
        </Card>
      </Tray>
    );
  }

  const panelProps = {
    open: panel != null,
    onOpenChange: (open: boolean) => {
      if (!open) setPanel(undefined);
    },
    label: panel
      ? `${panel.data.kind} from ${panel.data.asker?.name ?? "the asker"}`
      : "Request details",
    contentKey: panel?.id,
    returnFocus: origin,
    children: panel && (
      <div ref={detail} tabIndex={isPhone ? -1 : undefined}>
        <DecisionCard
          request={panel}
          progress={progress[panel.id]}
          undo={(event) => {
            undo(panel.id, progress[panel.id], event.detail > 0, true);
          }}
          pick={(decision) => {
            hold(panel.id, decision);
          }}
        />
      </div>
    ),
  };

  return (
    <div
      ref={content}
      className={isCount ? countStyles.countExample : styles.examples}
      data-placement={placement}
      data-compact={compact || undefined}
      role={isPhone && panel ? "main" : undefined}
    >
      {isPhone ? (
        <SidePanel
          {...panelProps}
          variant="push"
          phoneBackLabel="Inbox"
          phoneActions={
            panel && <h1 className={styles.phoneTitle}>{panel.data.kind}</h1>
          }
          list={
            <PhoneStoryShell tab="Inbox" inbox={5} covered={panel != null}>
              {example}
            </PhoneStoryShell>
          }
        />
      ) : (
        <>
          {example}
          <SidePanel {...panelProps} variant="overlay" />
        </>
      )}
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </div>
  );
}

export function RequestStates() {
  const [progress, setProgress] = useState<Progress | undefined>(() => ({
    decision: { ...answer("Keep 20%", "row"), option: "Keep 20%" },
    until: Date.now() + holdMs - 4_000,
    paused: true,
    state: "held",
  }));
  const activeProgress = useRef(progress);
  const [withdrawn, setWithdrawn] = useState(false);
  const first = useRef<HTMLDivElement>(null);

  function updateProgress(next?: Progress) {
    activeProgress.current = next;
    setProgress(next);
  }

  function settle(entry: Progress) {
    if (activeProgress.current !== entry || entry.state !== "held") return;
    const hadFocus = first.current?.contains(document.activeElement);
    updateProgress({ ...entry, state: "resolved" });
    if (hadFocus) first.current?.focus({ preventScroll: true });
  }

  const settleFromTimer = useEffectEvent(settle);

  useLayoutEffect(() => {
    if (progress?.state !== "held" || progress.paused) return;
    return scheduleDeadline(progress.until, () => {
      settleFromTimer(progress);
    });
  }, [progress]);

  function undo(entry: Progress) {
    if (activeProgress.current !== entry) return;
    if (!entry.paused && Date.now() >= entry.until) {
      settle(entry);
      return;
    }
    updateProgress();
    requestAnimationFrame(() => {
      focusOption(first.current, entry.decision.option);
    });
  }

  const own = storyRequest("s1");
  const viewer = storyRequest("o4");
  const state = (label: string, children: ReactNode) => (
    <section className={styles.state}>
      <h3>{label}</h3>
      {children}
    </section>
  );
  return (
    <Card className={styles.states}>
      {state(
        "Held",
        <RequestRow
          request={student.data}
          variant="inbox"
          ref={first}
          data-request={student.id}
          tabIndex={-1}
          result={
            progress?.state === "held" ? (
              <RequestRowHeld
                {...heldProps(progress)}
                variant="line"
                size="sm"
                undoRef={progress.paused ? undefined : focusUndo}
                onUndo={() => {
                  undo(progress);
                }}
              />
            ) : (
              progress && (
                <Outcome status={progress.decision.status}>
                  {recorded(progress.decision)}
                </Outcome>
              )
            )
          }
          actions={
            <RowAnswerOptions
              request={student}
              placement="inbox"
              onPick={(pick) => {
                updateProgress({
                  state: "held",
                  until: Date.now() + holdMs,
                  decision: fromPick(pick, "row"),
                });
              }}
            />
          }
        />,
      )}
      {state(
        "Resolved",
        <RequestRow
          request={storyRequest("r1").data}
          variant="inbox"
          result={
            <Outcome status={{ object: "request", state: "approved" }}>
              You approved $1,240 · on the web · 10:24 AM
            </Outcome>
          }
        />,
      )}
      {state(
        "Already answered",
        <RequestRow
          request={student.data}
          variant="inbox"
          result={
            <div className={styles.already}>
              <Icon icon={MessageSquare} />
              <div>
                <p>
                  <strong>Already answered by you in chat at 10:24 AM</strong>
                </p>
                <p>“Keep 20%” · your pick, Lower to 15%, wasn't recorded</p>
              </div>
            </div>
          }
        />,
      )}
      {state(
        "Withdrawn",
        <RequestRow
          request={storyRequest("r8").data}
          variant="inbox"
          dimmed
          result={
            <Outcome status={{ object: "request", state: "withdrawn" }}>
              Tide withdrew it at 9:40 AM
            </Outcome>
          }
        />,
      )}
      {state(
        "Stale",
        <RequestRow
          request={storyRequest("r5").data}
          variant="inbox"
          dimmed
          result={
            <Outcome status={{ object: "request", state: "stale" }}>
              Its target has a newer version · left your counts
            </Outcome>
          }
        />,
      )}
      {state(
        "Viewer",
        <RequestRow
          request={viewer.data}
          variant="inbox"
          result={
            <Outcome
              status={{ object: "request", state: "waiting", who: viewer.who }}
            >
              You're a Viewer in Crew launch · read only
            </Outcome>
          }
        />,
      )}
      {state(
        "Your own request",
        <RequestRow
          request={own.data}
          variant="inbox"
          provenance={
            <p className={styles.byline}>
              You asked <strong>{own.who}</strong>
            </p>
          }
          result={
            withdrawn ? (
              <Outcome status={{ object: "request", state: "withdrawn" }}>
                <span role="status">You withdrew it · 10:24 AM</span>
              </Outcome>
            ) : (
              <Outcome
                status={{ object: "request", state: "waiting", who: own.who }}
              >
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => {
                    setWithdrawn(true);
                  }}
                >
                  Withdraw
                </Button>
              </Outcome>
            )
          }
        />,
      )}
    </Card>
  );
}
