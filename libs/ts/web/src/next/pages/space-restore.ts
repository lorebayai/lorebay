"use client";

import { useTranslations } from "#translator";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { useRef, useState } from "react";

import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import { restoreSpaceAction } from "../actions/space-settings";
import { networkResult } from "./network-result";

type RestoreAttempt = {
  at: string | undefined;
  key: string;
  outcome: WriteOutcome;
};

export function useRestoreSpace(namespace: string) {
  const t = useTranslations();
  const refresh = useAppRefresh();
  const pending = useRef(new Set<string>());
  const [attempts, setAttempts] = useState<
    Partial<Record<string, RestoreAttempt>>
  >({});
  function clear(id: string) {
    setAttempts((current) => ({ ...current, [id]: undefined }));
  }

  function attemptFor(id: string, at: string | undefined) {
    const attempt = attempts[id];
    return attempt?.at === at ? attempt : undefined;
  }

  async function run(id: string, at: string | undefined) {
    const archive = `${id}/${at ?? ""}`;
    const attempt = attemptFor(id, at);
    if (pending.current.has(archive) || attempt?.outcome.kind === "pending")
      return;
    pending.current.add(archive);
    const key =
      attempt?.outcome.kind === "unknown" ? attempt.key : newIdempotencyKey();
    setAttempts((current) => ({
      ...current,
      [id]: { at, key, outcome: { kind: "pending" } },
    }));
    function settle(outcome?: WriteOutcome) {
      setAttempts((current) =>
        current[id]?.key === key
          ? { ...current, [id]: outcome && { at, key, outcome } }
          : current,
      );
    }
    const unavailable = () =>
      t("web.spaces.namespace.unavailable", { brand: t("brand") });
    try {
      const result = await networkResult(() =>
        restoreSpaceAction({ namespace, space: id, idempotencyKey: key }),
      );
      if (result.ok) {
        // A replay can return a newer archive of the same space.
        if (result.value.state === "archived") settle();
        refresh();
        return result.value.state === "archived" ? undefined : result.value;
      }
      const unanswered =
        result.code === "unavailable" ||
        result.code === "idempotency.in_progress";
      settle({
        kind: unanswered ? "unknown" : "refused",
        message: refusalText(t, result) ?? unavailable(),
      });
      if (result.code === "not_found.generic") refresh();
    } catch {
      settle({ kind: "unknown", message: unavailable() });
    } finally {
      pending.current.delete(archive);
    }
  }

  return { attempts, attemptFor, run, clear };
}
