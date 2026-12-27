"use client";

import { useTranslations } from "#translator";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { useCallback, useRef, useState } from "react";

import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import { restoreSpaceAction } from "../actions/space-settings";
import { networkResult } from "./network-result";

export function useRestoreSpace(namespace: string) {
  const t = useTranslations();
  const refresh = useAppRefresh();
  const keys = useRef(new Map<string, string>());
  const pending = useRef(new Set<string>());
  const [outcomes, setOutcomes] = useState<
    Partial<Record<string, WriteOutcome>>
  >({});
  const clear = useCallback((id: string) => {
    keys.current.delete(id);
    setOutcomes((current) => ({ ...current, [id]: undefined }));
  }, []);

  async function run(id: string) {
    if (pending.current.has(id) || outcomes[id]?.kind === "pending") return;
    pending.current.add(id);
    const key = keys.current.get(id) ?? newIdempotencyKey();
    keys.current.set(id, key);
    setOutcomes((current) => ({ ...current, [id]: { kind: "pending" } }));
    const unavailable = () =>
      t("web.spaces.namespace.unavailable", { brand: t("brand") });
    try {
      const result = await networkResult(() =>
        restoreSpaceAction({ namespace, space: id, idempotencyKey: key }),
      );
      if (result.ok) {
        refresh();
        return;
      }
      const unanswered =
        result.code === "unavailable" ||
        result.code === "idempotency.in_progress";
      if (!unanswered) keys.current.delete(id);
      setOutcomes((current) => ({
        ...current,
        [id]: {
          kind: unanswered ? "unknown" : "refused",
          message: refusalText(t, result) ?? unavailable(),
        },
      }));
      if (result.code === "not_found.generic") refresh();
    } catch {
      setOutcomes((current) => ({
        ...current,
        [id]: { kind: "unknown", message: unavailable() },
      }));
    } finally {
      pending.current.delete(id);
    }
  }

  return { outcomes, run, clear };
}
