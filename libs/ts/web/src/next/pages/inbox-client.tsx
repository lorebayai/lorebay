"use client";

import { Button } from "@lorebay/ui/button";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import { Notice } from "@lorebay/ui/notice";
import { useRouter } from "next/navigation";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";

import type { GoalConfirmation } from "../../api/goal-confirmation";
import {
  requiresInboxHandoff,
  type InboxOperation,
  type InboxRequest,
  type NotMe,
} from "../../api/requests";
import { matchRoute } from "../../routes";
import type { FrameData } from "../../server/frame";
import { newIdempotencyKey } from "../../shell/action-result";
import { ActionDialog } from "../../shell/dialog-parts";
import { useAppNavigate } from "../../shell/navigation";
import type {
  InboxDecisionBinding,
  InboxDecisionResult,
  InboxSelection,
  InboxSubject,
} from "../../views/catch-up/notifications/inbox/inbox-model";
import { InboxView } from "../../views/catch-up/notifications/inbox/inbox-view";
import {
  ageText,
  type DecisionDetails,
  type HeldPick,
  type Outcome,
} from "../../views/spaces/requests/request";
import {
  focusInbox,
  olderInbox,
  refreshInbox,
  submitInbox,
  type InboxDetail,
  type InboxFocus,
  type InboxIntent,
  type InboxReceipt,
  type InboxScope,
} from "../actions/inbox";
import type {
  InboxData,
  InboxFilters,
  InboxItem,
  InboxPageData,
} from "./inbox-data";
import { GoalConfirmationView } from "../../views/spaces/requests/waiting-on-you/goal-confirmation-view";
import {
  activityTime,
  asRequestAddress,
  decisionActions,
  exactDecision,
  endOfDay,
  inboxFilterChoices,
  filterSelections,
  operationVerb,
  readFocus,
  requestRowActivity,
  requestView,
  resolutionOutcome,
  reversalBinding,
  updateActivity,
} from "./inbox-projection";

const phoneMedia = "(width <= 760px)";
const noHold = new Set<string>();
const empty = {};
type Older = "idle" | "loading" | "error" | "done";
type FocusState = {
  source: InboxItem;
  detail?: InboxDetail;
  expired?: string;
  receivedAt: number;
};

function subscribePhone(notify: () => void) {
  const media = matchMedia(phoneMedia);
  media.addEventListener("change", notify);
  return () => {
    media.removeEventListener("change", notify);
  };
}

function itemId(item: InboxItem) {
  return "row" in item ? item.row.id : item.update.id;
}

function appendPage(base: InboxData, page: InboxPageData): InboxData {
  const ids = new Set(base.items.map(itemId));
  const previous = new Set(base.waiting?.items.map(({ id }) => id));
  const waiting =
    base.waiting && page.waiting
      ? {
          ...base.waiting,
          ...page.waiting,
          items: [
            ...base.waiting.items,
            ...page.waiting.items.filter(({ id }) => !previous.has(id)),
          ],
          also_decide: base.waiting.also_decide,
          resolved: base.waiting.resolved,
        }
      : base.waiting;
  return {
    ...base,
    waiting,
    cursor: page.cursor,
    items: [
      ...base.items,
      ...page.items.filter((item) => !ids.has(itemId(item))),
    ],
  };
}

function deadlineOf(
  hold: { deadline: string; server_time: string },
  receivedAt = Date.now(),
) {
  return (
    receivedAt +
    Math.max(0, Date.parse(hold.deadline) - Date.parse(hold.server_time))
  );
}

type Accepted = {
  intent: InboxIntent;
  key: string;
  row: string;
  scope: InboxScope;
  respond: (receipt: InboxReceipt) => void;
};

type GoalIntent = Extract<InboxIntent, { kind: "goal-preview" }>;
type GoalConsent = { intent: GoalIntent; preview: GoalConfirmation };

type Preview = {
  source: InboxFocus;
  target: NotMe;
  space: Extract<InboxIntent, { kind: "not-me" }>["space"];
  row: string;
  items: unknown[];
};

export function InboxClient({
  scope,
  data,
  frame,
  filters,
  permissions,
  webBase,
  addressed,
}: {
  scope: InboxScope;
  data: InboxData;
  frame: FrameData;
  filters: InboxFilters;
  permissions: ReadonlySet<string>;
  webBase: string;
  addressed?: string;
}) {
  const router = useRouter();
  const navigate = useAppNavigate();
  const phone = useSyncExternalStore(
    subscribePhone,
    () => matchMedia(phoneMedia).matches,
    () => false,
  );
  const [windowState, setWindow] = useState({ origin: data, data, filters });
  const [selection, select] = useState<InboxSelection>();
  const [focus, setFocus] = useState<FocusState>();
  const [errorRows, setErrors] = useState<Readonly<Record<string, string>>>({});
  const [readError, setReadError] = useState<string>();
  const [loading, setLoading] = useState(false);
  const [older, setOlder] = useState<Older>(data.cursor ? "idle" : "done");
  const [failedWrites, setFailedWrites] = useState<Accepted[]>([]);
  const [preview, setPreview] = useState<Preview>();
  const [goalConsent, setGoalConsent] = useState<GoalConsent>();
  const [sendingPreview, setSendingPreview] = useState(false);
  const [receipt, setReceipt] = useState<string>();
  const [localDecision, setLocalDecision] = useState<
    Record<string, InboxDecisionResult>
  >({});
  const [reversalHold, setReversalHold] = useState<{
    row: string;
    target: NotMe;
    until: number;
  }>();
  const [agentChoices, setAgentChoices] = useState(
    () => new Map<string, string>(),
  );
  const [readOverrides, setReadOverrides] = useState<Record<string, boolean>>(
    {},
  );
  const sequence = useRef(0);
  const focusSequence = useRef(0);
  const latest = useRef(windowState);
  const originChanged = windowState.origin !== data;
  if (originChanged) {
    setWindow({
      origin: data,
      data,
      filters: {
        ...filters,
        agent: windowState.filters.agent,
        unread: windowState.filters.unread,
      },
    });
    setOlder(data.cursor ? "idle" : "done");
    setFocus(undefined);
    setReadOverrides({});
    setReadError(undefined);
  }
  const current = windowState.data;
  const query = windowState.filters;
  const waiting = current.waiting;
  const waitingRows = waiting?.items ?? [];
  const also = waiting?.also_decide ?? [];
  const resolved = waiting?.resolved ?? [];
  const allRows = current.items;
  const rows: InboxItem[] =
    query.tab === "all"
      ? allRows
      : [...waitingRows, ...also, ...resolved].map((row) => ({ row }));
  const addressedItem =
    addressed &&
    rows.find(
      (item) =>
        "row" in item &&
        (item.row.id === addressed || item.row.key === addressed),
    );
  const selected =
    rows.find((item) => itemId(item) === selection?.id) ||
    addressedItem ||
    (query.tab === "waiting"
      ? rows.find((item) => "row" in item && item.row.state === "open")
      : rows[0]);
  const detail =
    focus && selected && itemId(focus.source) === itemId(selected)
      ? focus.detail
      : undefined;
  const selectedId = selected ? itemId(selected) : undefined;

  useEffect(() => {
    latest.current = windowState;
  }, [windowState]);

  useEffect(() => {
    if (!selected) return;
    let active = true;
    const generation = focusSequence.current;
    void focusInbox(scope, readFocus(selected)).then((result) => {
      if (!active || generation !== focusSequence.current) return;
      if (result.ok)
        setFocus((before) => ({
          source: selected,
          detail: result.value,
          receivedAt: Date.now(),
          expired: before?.expired,
        }));
      else
        setErrors((previous) => ({
          ...previous,
          [itemId(selected)]: result.detail ?? "This record is unavailable.",
        }));
    });
    return () => {
      active = false;
    };
  }, [scope, selected, selection]);

  const [agentsFrom, setAgentsFrom] = useState<InboxData>();
  if (agentsFrom !== current) {
    setAgentsFrom(current);
    const next = new Map<string, string>();
    function rememberAgent({ id, name }: { id: string; name: string }) {
      next.set(id, name);
    }
    for (const item of current.items) {
      if ("row" in item && item.row.asker.kind === "agent")
        rememberAgent(item.row.asker);
      if ("update" in item && item.update.agent)
        rememberAgent(item.update.agent);
    }
    for (const row of current.waiting?.items ?? [])
      if (row.asker.kind === "agent") rememberAgent(row.asker);
    if (next.size) setAgentChoices(new Map([...agentChoices, ...next]));
  }

  async function refresh(next: InboxFilters, changeSource = false) {
    const generation = ++sequence.current;
    if (changeSource) {
      focusSequence.current++;
      select(undefined);
      setFocus(undefined);
      setLoading(true);
      setWindow((before) => ({ ...before, filters: next }));
      setOlder("idle");
    }
    setReadError(undefined);
    const result = await refreshInbox(scope, next);
    if (generation !== sequence.current) return;
    setLoading(false);
    if (!result.ok) {
      setReadError(result.detail ?? "The Inbox couldn’t load.");
      return;
    }
    setWindow((before) => ({
      origin: before.origin,
      data: result.value,
      filters: next,
    }));
    setReadOverrides({});
    setOlder(result.value.cursor ? "idle" : "done");
  }

  useEffect(() => {
    const wanted = latest.current.filters;
    if (!wanted.agent && !wanted.unread) return;
    let active = true;
    const generation = ++sequence.current;
    void refreshInbox(scope, wanted).then((result) => {
      if (!active || generation !== sequence.current) return;
      if (!result.ok) {
        setReadError(result.detail ?? "The Inbox couldn’t load.");
        return;
      }
      setWindow({ origin: data, data: result.value, filters: wanted });
      setOlder(result.value.cursor ? "idle" : "done");
    });
    return () => {
      active = false;
    };
  }, [data, scope]);

  const focusedRequest = detail?.kind === "request" ? detail : undefined;
  const currentHold = focusedRequest?.row.hold;
  const activeClock = currentHold?.state === "held" ? currentHold : undefined;
  const localClock = focusedRequest
    ? localDecision[focusedRequest.row.id]?.held?.until
    : undefined;
  const clockRow = focusedRequest?.row.id;
  const clockExpiry =
    activeClock && focus?.expired !== activeClock.deadline
      ? (localClock ?? deadlineOf(activeClock, focus?.receivedAt))
      : localClock;
  useEffect(() => {
    if (!clockExpiry || !clockRow) return;
    const timer = setTimeout(
      () => {
        setFocus((before) =>
          before ? { ...before, expired: activeClock?.deadline } : before,
        );
        setLocalDecision((before) =>
          Object.fromEntries(
            Object.entries(before).filter(([id]) => id !== clockRow),
          ),
        );
        const generation = sequence.current;
        void refreshInbox(scope, latest.current.filters).then((result) => {
          if (generation !== sequence.current) return;
          if (result.ok)
            setWindow((before) => ({ ...before, data: result.value }));
          else setReadError(result.detail ?? "The Inbox couldn’t load.");
        });
      },
      Math.max(0, clockExpiry - Date.now()),
    );
    return () => {
      clearTimeout(timer);
    };
  }, [activeClock?.deadline, clockExpiry, clockRow, scope]);

  useEffect(() => {
    if (!reversalHold) return;
    const timer = setTimeout(
      () => {
        setReversalHold(undefined);
        void refreshInbox(scope, latest.current.filters).then((result) => {
          if (result.ok)
            setWindow((before) => ({ ...before, data: result.value }));
          else setReadError(result.detail ?? "The Inbox couldn’t load.");
        });
      },
      Math.max(0, reversalHold.until - Date.now()),
    );
    return () => {
      clearTimeout(timer);
    };
  }, [reversalHold, scope]);

  function changeFilters(next: InboxFilters) {
    const url = new URL(window.location.href);
    const keys = {
      view: next.tab === "all" ? "all" : undefined,
      sort: next.order === "default" ? undefined : next.order,
      kind: next.kind,
      space: next.space,
    };
    for (const [key, value] of Object.entries(keys)) {
      if (value) url.searchParams.set(key, value);
      else url.searchParams.delete(key);
    }
    url.searchParams.delete("request");
    window.history.replaceState(null, "", url);
    void refresh(next, true);
  }

  async function loadOlder() {
    if (!current.cursor || older === "loading") return;
    const generation = ++sequence.current;
    setOlder("loading");
    const result = await olderInbox(scope, query, current.cursor);
    if (generation !== sequence.current) return;
    if (!result.ok) {
      setOlder("error");
      return;
    }
    setWindow((before) => ({
      ...before,
      data: appendPage(before.data, result.value),
    }));
    setOlder(result.value.cursor ? "idle" : "done");
  }

  function recordError(row: string, detail?: string) {
    setErrors((before) =>
      detail
        ? { ...before, [row]: detail }
        : Object.fromEntries(
            Object.entries(before).filter(([id]) => id !== row),
          ),
    );
  }

  async function send(accepted: Accepted, retry = false) {
    const { intent, key, row } = accepted;
    recordError(row);
    let response: Awaited<ReturnType<typeof submitInbox>>;
    try {
      response = await submitInbox(
        accepted.scope,
        retry && (intent.kind === "decision" || intent.kind === "goal-confirm")
          ? { ...intent, retry: true }
          : intent,
        key,
      );
    } catch (error) {
      if (!(error instanceof TypeError)) throw error;
      response = {
        ok: false,
        code: "unavailable",
        detail: "Lorebay couldn’t get the decision’s result. Try again.",
      };
    }
    if (!response.ok) {
      const detail = [
        response.detail ?? "Lorebay couldn’t save this change.",
        ...(response.fieldErrors ?? []).map(
          ({ field, detail }) => `${field}: ${detail}`,
        ),
      ].join(" ");
      recordError(row, detail);
      setReceipt(detail);
      setFailedWrites((previous) => {
        const other = previous.filter((item) => item.key !== key);
        return response.code === "unavailable" ? [...other, accepted] : other;
      });
      return false;
    }
    setFailedWrites((previous) => previous.filter((item) => item.key !== key));
    accepted.respond(response.value);
    return true;
  }

  function accept(
    intent: InboxIntent,
    row: string,
    respond: Accepted["respond"],
  ) {
    return send({ intent, key: newIdempotencyKey(), row, scope, respond });
  }

  function scoped(subject: InboxSubject, id: string, spaceId?: string) {
    return (
      subject.namespaceId === scope.namespaceId &&
      subject.id === id &&
      subject.spaceId === spaceId
    );
  }

  function decisionIntent(
    subject: InboxSubject,
    binding: InboxDecisionBinding,
    fields: Extract<InboxIntent, { kind: "decision" }>["fields"],
    undo?: boolean,
  ) {
    const row = focusedRequest?.row;
    if (!row || !scoped(subject, row.id, row.space?.id)) return;
    const decision = exactDecision(row, binding);
    if (!decision || !operationVerb(decision.operation)) return;
    return {
      kind: "decision" as const,
      request: asRequestAddress(row),
      operation: decision.operation as InboxOperation,
      targetId: row.target.id,
      bound: decision.bound,
      fields,
      undo,
    };
  }

  async function restartGoal(intent: GoalIntent) {
    setGoalConsent(undefined);
    const fresh = await focusInbox(scope, { request: intent.request });
    const read =
      fresh.ok && fresh.value.kind === "request" ? fresh.value : undefined;
    if (read)
      setFocus((before) =>
        before && itemId(before.source) === intent.request.id
          ? { ...before, detail: read }
          : before,
      );
    const current = read?.row.decisions.find(
      (operation) =>
        operation.operation === "confirm_goal" &&
        operation.bound.goal === intent.goal,
    );
    if (!fresh.ok) {
      recordError(
        intent.request.id,
        fresh.detail ?? "Lorebay couldn’t load the new review. Try again.",
      );
      return;
    }
    const revision = current?.bound.revision;
    if (
      !current ||
      requiresInboxHandoff(current) ||
      typeof revision !== "number"
    ) {
      setReceipt("This confirmation changed. Review the current request.");
      return;
    }
    await beginGoal({ ...intent, revision }, true);
  }

  function beginGoal(intent: GoalIntent, refreshed = false) {
    return accept(intent, intent.request.id, (result) => {
      if (result.kind === "goal-preview") {
        setGoalConsent({ intent, preview: result.preview });
      } else if (result.kind === "goal-changed") {
        if (refreshed)
          recordError(
            intent.request.id,
            "The checks changed again. Review the request and try again.",
          );
        else void restartGoal(intent);
      } else if (
        result.kind === "write" &&
        result.value.outcome === "waiting"
      ) {
        setReceipt(
          result.value.detail ?? "This confirmation is still waiting.",
        );
        void refresh(latest.current.filters);
      }
    });
  }

  function finishGoal(consent: GoalConsent) {
    if (
      sendingPreview ||
      consent.preview.checks.some(({ state }) => state === "claimed_pass")
    )
      return;
    setSendingPreview(true);
    void accept(
      { ...consent.intent, kind: "goal-confirm", preview: consent.preview },
      consent.intent.request.id,
      (result) => {
        if (result.kind === "goal-changed") {
          void restartGoal(consent.intent);
        } else if (result.kind === "write") {
          setGoalConsent(undefined);
          setReceipt(
            result.value.detail ??
              (result.value.outcome === "done"
                ? "Confirmed achieved."
                : "This confirmation is still waiting."),
          );
          void refresh(latest.current.filters);
        }
      },
    ).finally(() => {
      setSendingPreview(false);
    });
  }

  async function decide(
    subject: InboxSubject,
    binding: InboxDecisionBinding,
    answer: string,
    details?: DecisionDetails,
  ) {
    const raw = details?.reasonText ?? details?.reason;
    const choice = details?.reasonChoice;
    let fields: Extract<InboxIntent, { kind: "decision" }>["fields"];
    switch (binding.operation) {
      case "answer_request":
        fields = details?.pickedOptionId
          ? { option: details.pickedOptionId }
          : { text: answer };
        break;
      case "answer_goal":
        fields = { answer };
        break;
      case "return_task":
        fields = {
          reason: raw,
          tag:
            choice === "incomplete"
              ? "incomplete"
              : choice === "evidence"
                ? "needs_evidence"
                : choice === "errors"
                  ? "has_errors"
                  : undefined,
        };
        break;
      case "decline_task":
        fields = {
          reason:
            choice === "unneeded"
              ? "not_needed"
              : choice === "approach"
                ? "wrong_approach"
                : choice === "duplicate"
                  ? "duplicate"
                  : undefined,
          ofKey: choice === "duplicate" ? raw?.toUpperCase() : undefined,
        };
        break;
      case "decline_knowledge":
        fields = {
          reason:
            choice === "untrue"
              ? "not_true"
              : choice === "place"
                ? "wrong_place"
                : choice === "unneeded"
                  ? "not_needed"
                  : choice === "duplicate"
                    ? "duplicate"
                    : undefined,
          duplicateKey: choice === "duplicate" ? raw?.toUpperCase() : undefined,
          text: choice === "duplicate" ? undefined : raw,
        };
        break;
      default:
        fields = { reason: raw };
    }
    const intent = decisionIntent(subject, binding, fields);
    if (!intent) return;
    if (intent.operation === "confirm_goal") {
      const { request, bound } = intent;
      if (
        request.space &&
        typeof bound.goal === "string" &&
        typeof bound.revision === "number"
      ) {
        await beginGoal({
          kind: "goal-preview",
          request: { ...request, space: request.space },
          goal: bound.goal,
          revision: bound.revision,
        });
      }
      return;
    }
    let applied: InboxDecisionResult | undefined;
    await accept(intent, subject.id, (result) => {
      if (result.kind !== "write") return;
      const { value } = result;
      if (value.outcome !== "done") {
        setReceipt(
          value.detail ??
            (value.outcome === "waiting"
              ? "This decision is still waiting."
              : "Some changes were recorded."),
        );
        void refresh(latest.current.filters);
        return;
      }
      const hold = value.hold;
      const verb = operationVerb(intent.operation) ?? "Recorded";
      const outcome: Outcome = {
        verb,
        answer: hold?.kind === "pick" ? hold.option.label : answer,
      };
      if (hold?.kind === "pick") {
        const held = {
          outcome,
          held: { until: deadlineOf(hold) },
          undo: binding,
        };
        applied = held;
        setLocalDecision((before) => ({ ...before, [subject.id]: held }));
      } else {
        const terminal = { outcome: { ...outcome, message: value.detail } };
        if (
          intent.operation === "approve_knowledge" ||
          intent.operation === "decline_knowledge"
        )
          setReceipt(value.detail ?? "The decision was recorded.");
        else applied = terminal;
      }
      void refresh(latest.current.filters);
    });
    return applied;
  }

  function retryWrite(accepted: Accepted) {
    if (sendingPreview) return;
    setSendingPreview(true);
    void send(accepted, true).finally(() => {
      setSendingPreview(false);
    });
  }

  function reverse(
    next: Omit<Preview, "items">,
    phase: "preview" | "confirm" | "hold" | "undo",
    items?: unknown[],
  ) {
    const { row, target, source, space } = next;
    return accept(
      { kind: "not-me", source, target, space, phase, preview: items },
      row,
      (result) => {
        if (result.kind === "preview" || result.kind === "preview-changed") {
          if (result.items) setPreview({ ...next, items: result.items });
          else {
            setPreview(undefined);
            void reverse(next, "preview");
          }
        } else if (result.kind === "write" && result.value.outcome === "done") {
          const hold = result.value.hold;
          setPreview(undefined);
          if (
            hold?.kind === "not_me" &&
            hold.state === "held" &&
            target.operation === "not_me_request"
          )
            setReversalHold({
              row,
              target: {
                ...target,
                mode: "hold",
                state: "held",
                hold: { ...hold, state: "held" },
              },
              until: deadlineOf(hold),
            });
          else setReversalHold(undefined);
          void focusInbox(scope, source).then((response) => {
            if (response.ok)
              setFocus((before) =>
                before && itemId(before.source) === row
                  ? { ...before, detail: response.value }
                  : before,
              );
          });
          if (phase !== "hold") void refresh(latest.current.filters);
        }
      },
    );
  }

  function reversal(
    subject: InboxSubject,
    binding: InboxDecisionBinding,
    undo: boolean,
  ) {
    const space =
      detail?.kind === "request" ? detail.row.space : detail?.update.space;
    if (!selected || !scoped(subject, itemId(selected), space?.id) || !detail)
      return;
    const currentTarget =
      detail.kind === "update"
        ? detail.update.not_me
        : [
            detail.row.resolution?.not_me,
            detail.row.acknowledged?.not_me,
            ...detail.row.hand_offs.map(({ not_me }) => not_me),
          ].find((target) => {
            if (!target) return false;
            const exact = reversalBinding(target);
            return (
              exact.operation === binding.operation &&
              exact.targetId === binding.targetId &&
              exact.version === binding.version
            );
          });
    const target =
      reversalHold?.row === subject.id ? reversalHold.target : currentTarget;
    if (!target || target.state !== (undo ? "held" : "available")) return;
    const exact = reversalBinding(target);
    if (
      exact.operation !== binding.operation ||
      exact.version !== binding.version ||
      exact.targetId !== binding.targetId
    )
      return;
    return reverse(
      {
        source: readFocus(selected),
        target,
        space: space ?? null,
        row: subject.id,
      },
      undo
        ? "undo"
        : target.operation === "not_me_request" && target.mode === "hold"
          ? "hold"
          : "preview",
    );
  }

  function mark(subject: InboxSubject, read?: boolean) {
    if (subject.namespaceId !== scope.namespaceId) return Promise.resolve();
    return accept(
      {
        kind: "mark",
        body:
          read === undefined
            ? { through: subject.id }
            : { update: subject.id, read },
      },
      subject.id,
      () => {
        if (read !== undefined)
          setReadOverrides((before) => ({ ...before, [subject.id]: read }));
        else void refresh(latest.current.filters);
      },
    ).then((ok) => {
      if (!ok) throw new Error("Inbox write refused");
    });
  }

  async function undo(subject: InboxSubject, binding: InboxDecisionBinding) {
    const intent = decisionIntent(subject, binding, {}, true);
    if (!intent) throw new Error("The held choice is unavailable");
    const ok = await accept(intent, subject.id, () => {
      setLocalDecision((before) =>
        Object.fromEntries(
          Object.entries(before).filter(([id]) => id !== subject.id),
        ),
      );
      void refresh(latest.current.filters);
    });
    if (!ok) throw new Error("Inbox write refused");
  }

  const nav = {
    released: frame.released,
    permissions,
    restrictedTo: frame.restrictedTo,
    namespace: scope.namespace,
    spaces: frame.spaces,
    onNavigate: navigate,
  };
  const first = allRows[0];
  const time = waiting
    ? Date.parse(waiting.server_time)
    : first
      ? Date.parse(
          "row" in first ? first.row.asked_at : first.update.occurred_at,
        )
      : 0;
  const viewRow = (raw: InboxRequest) =>
    requestView(
      focusedRequest?.row.id === raw.id ? focusedRequest.row : raw,
      scope,
      time,
      focusedRequest?.row.id === raw.id ? focusedRequest : undefined,
    );
  const actualRow = (raw: InboxRequest) =>
    focusedRequest?.row.id === raw.id ? focusedRequest.row : raw;
  const outcomes: Record<string, Outcome | undefined> = {};
  const heldPicks: Record<string, HeldPick | undefined> = {};
  const canDecide = focusedRequest && focusedRequest.canRead;
  const decisionPolicy =
    canDecide && focusedRequest.row.state === "open"
      ? decisionActions(
          focusedRequest.row,
          focusedRequest.review && "value" in focusedRequest.review
            ? focusedRequest.review.value
            : undefined,
        )
      : undefined;
  if (focusedRequest && decisionPolicy) {
    const hold =
      activeClock?.kind === "pick" && focus?.expired !== activeClock.deadline
        ? activeClock
        : undefined;
    const binding = decisionPolicy.inline?.Answered;
    if (hold && binding) {
      decisionPolicy.undo = binding;
      outcomes[focusedRequest.row.id] = {
        verb: "Answered",
        answer: hold.option.label,
      };
      heldPicks[focusedRequest.row.id] = {
        until: localClock ?? deadlineOf(hold, focus?.receivedAt),
      };
    }
  }

  const spaces = Object.fromEntries(
    frame.spaces.map(({ id, name, href }) => [id, { name, href }]),
  );
  const updateRows = allRows.flatMap((item) =>
    "update" in item ? [item.update] : [],
  );
  const newest = updateRows.reduce<(typeof updateRows)[number] | undefined>(
    (before, update) =>
      !before || update.occurred_at > before.occurred_at ? update : before,
    undefined,
  );
  const unread = new Set(
    updateRows
      .filter(({ id, read }) => !(readOverrides[id] ?? read))
      .map(({ id }) => id),
  );
  const updates = allRows.map((item) => {
    if ("row" in item)
      return requestRowActivity(
        actualRow(item.row),
        viewRow(item.row),
        time,
        focusedRequest?.row.id === item.row.id,
      );
    const show =
      detail?.kind === "update" && detail.update.id === item.update.id
        ? detail
        : undefined;
    const act = updateActivity(item.update, time, webBase, show);
    const hold = reversalHold?.row === act.id ? reversalHold : undefined;
    if (hold && act.receipt)
      act.receipt = {
        ...act.receipt,
        takeBack: undefined,
        undoTakeBack: reversalBinding(hold.target),
      };
    return act;
  });
  const resolvedRows = resolved.map((row) => {
    const actual = actualRow(row);
    outcomes[row.id] = resolutionOutcome(actual);
    return requestRowActivity(
      actual,
      viewRow(row),
      time,
      focusedRequest?.row.id === row.id,
    );
  });
  for (const item of allRows)
    if ("row" in item && item.row.state === "resolved")
      outcomes[item.row.id] = resolutionOutcome(actualRow(item.row));
  const focusedRow = focusedRequest?.row;
  const history =
    focusedRow &&
    [
      ...focusedRow.hand_offs.map((entry) => ({
        at: entry.at,
        label:
          entry.kind === "hand_off"
            ? "Handed off"
            : entry.kind === "reassigned"
              ? "Reassigned"
              : "Passed on",
        text: `${entry.from.name} → ${entry.to.name} · ${entry.reason}`,
        target: entry.not_me,
      })),
      ...(focusedRow.acknowledged
        ? [
            {
              at: focusedRow.acknowledged.by,
              label: "Seen",
              text: `by ${activityTime(time, (time - Date.parse(focusedRow.acknowledged.by)) / 60_000, focusedRequest.timeZone).day}`,
              target: focusedRow.acknowledged.not_me,
            },
          ]
        : []),
    ].map(({ at, label, text, target }) => ({
      id: focusedRow.id,
      space: focusedRow.space?.id,
      note: "",
      minutes: (time - Date.parse(at)) / 60_000,
      after:
        target?.state === "voided"
          ? `Taken back by ${target.voided_by.name}`
          : undefined,
      receipt: {
        verb: label,
        text,
        channel: "",
        takeBack:
          target?.state === "available" && focusedRequest.canRead
            ? reversalBinding(target)
            : undefined,
      },
    }));
  const manage = decisionPolicy?.inline;
  const transfer = manage?.Reassigned ?? manage?.["Handed off"];
  const acknowledge = manage?.Acknowledged;
  const timeZone = focusedRequest?.timeZone;
  const people = focusedRow?.deciders ?? [];
  const eligible = people.filter(
    (person) => people.filter(({ name }) => name === person.name).length === 1,
  );
  const days = timeZone
    ? Array.from({ length: 7 }, (_, index) => {
        const currentDay = new Intl.DateTimeFormat("sv-SE", {
          timeZone,
          year: "numeric",
          month: "2-digit",
          day: "2-digit",
        }).format(new Date(time));
        return new Date(
          Date.parse(currentDay + "T00:00:00Z") + index * 86_400_000,
        )
          .toISOString()
          .slice(0, 10);
      })
    : [];
  const selectedView = selectedId
    ? {
        id: selectedId,
        section:
          query.tab === "all"
            ? ("all" as const)
            : resolved.some(({ id }) => id === selectedId)
              ? ("resolved" as const)
              : ("queue" as const),
      }
    : undefined;
  const serverHead = waiting?.head;
  const head = serverHead && {
    blocking: serverHead.blocking,
    other: serverHead.total - serverHead.blocking,
    oldest: serverHead.oldest_asked_at
      ? ageText(
          Math.floor((time - Date.parse(serverHead.oldest_asked_at)) / 60_000),
        )
      : undefined,
    verbs: (["answer", "approve", "review", "decide"] as const).map((verb) => ({
      verb,
      count: serverHead.by_verb[verb],
    })),
    alsoDecide: waiting.also_decide_count,
    resolved: resolved.length,
  };
  const spaceOptions = frame.spaces.flatMap(({ href, name }) => {
    const path = new URL(href).pathname.slice(
      new URL(webBase).pathname.replace(/\/+$/u, "").length,
    );
    const slug = matchRoute(path)?.params.space;
    return slug ? [{ slug, name }] : [];
  });
  const failedGoal = goalConsent
    ? failedWrites.findLast(
        ({ intent, row }) =>
          intent.kind === "goal-confirm" &&
          row === goalConsent.intent.request.id &&
          intent.preview.revision === goalConsent.preview.revision,
      )
    : undefined;
  const restart = () => {
    void refresh(query);
  };
  return (
    <>
      {readError && (
        <Notice tone="danger" role="alert">
          {readError}{" "}
          <Button size="sm" onClick={restart}>
            Try again
          </Button>
        </Notice>
      )}
      {!goalConsent &&
        failedWrites.map((failed) => (
          <Notice key={failed.key} tone="danger" role="alert">
            {errorRows[failed.row] ??
              "Lorebay couldn’t get the decision’s result."}{" "}
            <Button
              size="sm"
              onClick={() => {
                retryWrite(failed);
              }}
              disabled={sendingPreview}
            >
              Try again
            </Button>
          </Notice>
        ))}
      {receipt && !failedWrites.length && (
        <Notice role="status">{receipt}</Notice>
      )}
      <InboxView
        namespaceId={scope.namespaceId}
        navigation={nav}
        webBase={webBase}
        phone={phone}
        tab={query.tab}
        filters={filterSelections(query)}
        filterChoices={inboxFilterChoices(
          query.tab,
          spaceOptions,
          agentChoices,
        )}
        order={query.order}
        selected={selectedView}
        status={loading ? "loading" : readError ? "stale" : "ready"}
        requests={waitingRows.map(viewRow)}
        alsoDecide={also.map(viewRow)}
        resolved={resolvedRows}
        updates={updates}
        outcomes={outcomes}
        heldPicks={heldPicks}
        recentOutcomes={noHold}
        settledChanges={empty}
        unread={unread}
        spaces={spaces}
        actors={empty}
        provenance={empty}
        readTime={(minutes) => activityTime(time, minutes)}
        count={serverHead?.total ?? frame.counts.waiting}
        head={head}
        markThrough={newest?.id}
        errors={errorRows}
        history={
          focusedRow && history ? { [focusedRow.id]: history } : undefined
        }
        management={
          focusedRow && (transfer || acknowledge)
            ? {
                [focusedRow.id]: {
                  transfer:
                    transfer &&
                    (transfer.operation === "reassign_request"
                      ? {
                          intent: "reassign",
                          eligible: eligible.map(({ name }) => name),
                          assignedTo: focusedRow.waits_on.name,
                        }
                      : {
                          intent: "hand-off",
                          eligible: eligible.map(({ name }) => name),
                        }),
                  canAcknowledge: Boolean(acknowledge && timeZone),
                },
              }
            : undefined
        }
        answerDays={days}
        onTransfer={async (subject, person, reason) => {
          const to = eligible.find(({ name }) => name === person)?.id;
          const intent =
            transfer && to && decisionIntent(subject, transfer, { to, reason });
          if (
            !intent ||
            !(await accept(intent, subject.id, () => {
              void refresh(latest.current.filters);
            }))
          )
            throw new Error("Inbox write refused");
        }}
        onAnswerLater={async (subject, day) => {
          const intent =
            acknowledge &&
            timeZone &&
            days.includes(day) &&
            decisionIntent(subject, acknowledge, {
              by: endOfDay(day, timeZone),
              timeZone,
            });
          if (
            !intent ||
            !(await accept(intent, subject.id, () => {
              void refresh(latest.current.filters);
            }))
          )
            throw new Error("Inbox write refused");
        }}
        takenBack={reversalHold?.row}
        decisions={
          focusedRequest && decisionPolicy
            ? { [focusedRequest.row.id]: decisionPolicy }
            : empty
        }
        unavailable={
          focusedRequest?.row.held_space_detail && !decisionPolicy
            ? {
                [focusedRequest.row.id]: {
                  words: focusedRequest.row.held_space_detail,
                  when: "",
                },
              }
            : undefined
        }
        shortcutsEnabled={frame.singleKeyShortcuts}
        initiallyOpen={Boolean(addressedItem)}
        initiallyResolved={waitingRows.length === 0 && resolved.length > 0}
        older={older === "done" && !current.cursor ? undefined : older}
        onTabChange={(tab) => {
          changeFilters({
            tab,
            order: "default",
            space: query.space,
            agent: query.agent,
          });
        }}
        onFiltersChange={(value: FilterSelections) => {
          changeFilters({
            ...query,
            space: value.space?.at(-1),
            kind: value.kind?.at(-1),
            agent: value.agent?.at(-1),
            unread: Boolean(value.unread?.length),
          });
        }}
        onOrderChange={(order) => {
          changeFilters({ ...query, order });
        }}
        onSelect={(next) => {
          select(next);
          if (selectedId !== next.id) {
            setFocus(undefined);
            setReceipt(undefined);
          }
        }}
        onDecision={decide}
        onUndo={undo}
        onTakeBack={async (subject, binding) => {
          await reversal(subject, binding, false);
        }}
        onUndoTakeBack={async (subject, binding) => {
          await reversal(subject, binding, true);
        }}
        onLeaveOutcome={() => {
          setReceipt(undefined);
        }}
        onReadChange={mark}
        onMarkAllRead={mark}
        onLoadOlder={() => {
          void loadOlder();
        }}
        onRetry={() => {
          if (data.waiting || data.items.length) restart();
          else router.refresh();
        }}
      />
      {goalConsent && (
        <GoalConfirmationView
          preview={goalConsent.preview}
          phone={phone}
          base={webBase}
          navigation={nav}
          pending={sendingPreview}
          error={errorRows[goalConsent.intent.request.id]}
          retry={
            failedGoal
              ? () => {
                  retryWrite(failedGoal);
                }
              : undefined
          }
          handoff={
            focusedRequest?.row.id === goalConsent.intent.request.id
              ? focusedRequest.handoff
              : undefined
          }
          onConfirm={() => {
            finishGoal(goalConsent);
          }}
          onClose={() => {
            setGoalConsent(undefined);
          }}
        />
      )}
      {preview && (
        <ActionDialog
          title="What taking it back changes"
          backLabel="Back to Inbox"
          phone={phone}
          onClose={() => {
            setPreview(undefined);
          }}
          actions={
            <>
              <Button
                onClick={() => {
                  setPreview(undefined);
                }}
              >
                Cancel
              </Button>
              <Button
                variant="primary"
                loading={sendingPreview}
                loadingLabel="Taking it back…"
                onClick={() => {
                  if (sendingPreview) return;
                  setSendingPreview(true);
                  void reverse(preview, "confirm", preview.items).finally(
                    () => {
                      setSendingPreview(false);
                    },
                  );
                }}
              >
                Take it back
              </Button>
            </>
          }
        >
          <ul>
            {preview.items.flatMap((item, index) =>
              typeof item === "string" ? [<li key={index}>{item}</li>] : [],
            )}
          </ul>
        </ActionDialog>
      )}
    </>
  );
}
