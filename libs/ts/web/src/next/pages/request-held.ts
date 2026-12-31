"use client";

import { useTranslations } from "#translator";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { useSyncExternalStore } from "react";

import { firstRetryMs, nextRetryMs, pause } from "../../live/page-reads";
import type { NotMe } from "../../api/requests";
import type { ActionResult } from "../../shell/action-result";
import { writeKeyOutcomeAction } from "../actions/request";
import { networkResult } from "./network-result";

const words = {
  asking: { kind: "pending", key: "web.requests.heldAnswer.asking" },
  offline: { kind: "pending", key: "web.requests.heldAnswer.askOffline" },
  refused: { kind: "refused", key: "web.requests.heldAnswer.refusedFallback" },
  not_received: { kind: "refused", key: "web.requests.heldAnswer.notReceived" },
  unverifiable: {
    kind: "unknown",
    key: "web.requests.heldAnswer.unverifiable",
  },
} as const satisfies Record<
  string,
  { kind: WriteOutcome["kind"]; key: string }
>;

type Status = keyof typeof words | "sending";
type Records = {
  byId: ReadonlyMap<string, Status>;
  activeIds: ReadonlySet<string>;
  lockedIds: ReadonlySet<string>;
};
const empty: ReadonlyMap<string, Records> = new Map();
const unlocked: ReadonlySet<string> = new Set();
let decisions = empty;
const listeners = new Set<() => void>();

export function entryTakeBackDecisionId(entryId: string) {
  return `not-me:${entryId}`;
}

export function entryTakeBackOutcomeId(
  entryId: string,
  { mark, version }: { mark?: string; version?: number },
) {
  return `${entryTakeBackDecisionId(entryId)}:${mark === undefined ? `version:${String(version)}` : `mark:${mark}`}`;
}

export function reversalOutcomeId(
  target:
    | NotMe
    | Pick<Extract<NotMe, { decision: string }>, "operation" | "decision">,
  proposalId?: string,
) {
  if (proposalId) return `not-me:proposal:${proposalId}`;
  if (target.operation === "not_me_knowledge")
    return entryTakeBackOutcomeId(target.entry.id, target);
  return `not-me:${target.operation === "not_me_request" ? "request" : "verdict"}:${target.decision}`;
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function active(status: Status | undefined) {
  return status === "sending" || status === "asking" || status === "offline";
}

function unresolved(status: Status | undefined) {
  return active(status) || status === "unverifiable";
}

function setStatus(
  namespace: string,
  ids: readonly string[],
  status?: Status,
  outcomeId?: string,
) {
  const records = new Map(decisions.get(namespace)?.byId);
  for (const id of ids) {
    if (status && (outcomeId === undefined || id === outcomeId))
      records.set(id, status);
    else records.delete(id);
  }
  const activeIds = new Set(
    [...records].flatMap(([id, status]) => (active(status) ? [id] : [])),
  );
  const lockedIds = new Set(
    [...records].flatMap(([id, status]) => (unresolved(status) ? [id] : [])),
  );
  decisions = new Map(decisions).set(namespace, {
    byId: records,
    activeIds,
    lockedIds,
  });
  for (const listener of listeners) listener();
}

function onReconnect() {
  return new Promise<void>((resolve) => {
    function done() {
      window.removeEventListener("online", done);
      resolve();
    }
    window.addEventListener("online", done);
    if (navigator.onLine) done();
  });
}

function retryDelay(header?: string) {
  const delay = header ? Number(header) * 1000 : NaN;
  return Number.isFinite(delay)
    ? Math.min(Math.max(firstRetryMs(), delay), nextRetryMs(Infinity))
    : firstRetryMs();
}

async function ask(namespace: string, ids: readonly string[], key: string) {
  let delay = firstRetryMs();
  for (;;) {
    if (!navigator.onLine) {
      setStatus(namespace, ids, "offline");
      await onReconnect();
      delay = firstRetryMs();
    }
    setStatus(namespace, ids, "asking");
    const result = await networkResult(() =>
      writeKeyOutcomeAction({ namespace, key }),
    );
    if (result.ok) return result.value;
    if (result.code === "idempotency.in_progress") {
      if (navigator.onLine)
        await pause(
          retryDelay("retryAfter" in result ? result.retryAfter : undefined),
        );
      continue;
    }
    if (result.code !== "unavailable") return "unverifiable";
    if (navigator.onLine) await pause(delay);
    delay = nextRetryMs(delay);
  }
}

function unknown(value: unknown) {
  return (
    value != null &&
    typeof value === "object" &&
    "kind" in value &&
    value.kind === "unknown_outcome"
  );
}

export function useDecisionOutcomes(namespace: string) {
  const t = useTranslations();
  const records = useSyncExternalStore(
    subscribe,
    () => decisions,
    () => empty,
  ).get(namespace);

  function notSent(ids: readonly string[], outcomeId?: string) {
    setStatus(
      namespace,
      outcomeId === undefined ? ids : [...ids, outcomeId],
      "not_received",
      outcomeId,
    );
  }

  async function run<T extends ActionResult<unknown>>(
    target: string | readonly string[],
    key: string,
    send?: () => Promise<T>,
    outcomeId?: string,
  ) {
    const targets = typeof target === "string" ? [target] : target;
    const ids = outcomeId === undefined ? targets : [...targets, outcomeId];
    if (ids.some((id) => unresolved(decisions.get(namespace)?.byId.get(id))))
      return;
    if (send && !navigator.onLine) {
      notSent(targets, outcomeId);
      return;
    }
    setStatus(namespace, ids, send ? "sending" : "asking");
    try {
      const result = send && (await networkResult(send));
      if (
        result &&
        (result.ok ? !unknown(result.value) : result.code !== "unavailable")
      ) {
        setStatus(namespace, ids);
        return result.ok || result.detail || result.messageKey
          ? result
          : { ...result, messageKey: words.refused.key };
      }
      const outcome = await ask(namespace, ids, key);
      if (outcome === "accepted") {
        setStatus(namespace, ids);
        return "accepted" as const;
      }
      setStatus(namespace, ids, outcome, outcomeId);
    } catch (error) {
      setStatus(namespace, ids);
      throw error;
    }
  }

  function describe(state: Status | undefined): WriteOutcome | undefined {
    if (!state || state === "sending") return;
    const { kind, key } = words[state];
    return { kind, message: t(key, { brand: t("brand") }) };
  }

  function outcome(id: string | undefined) {
    return describe(id === undefined ? undefined : records?.byId.get(id));
  }
  function status(id: string) {
    return decisions.get(namespace)?.byId.get(id);
  }

  return {
    run,
    notSent,
    outcome,
    locked: (id: string) => unresolved(records?.byId.get(id)),
    lost: records?.lockedIds ?? unlocked,
    active: records?.activeIds ?? unlocked,
    status,
    message: (id: string) => describe(status(id))?.message,
    notes: Object.fromEntries(
      [...(records?.byId.keys() ?? [])].map((id) => [id, outcome(id)]),
    ),
  };
}
