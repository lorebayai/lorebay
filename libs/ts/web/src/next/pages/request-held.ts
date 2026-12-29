"use client";

import { useTranslations } from "#translator";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { useState } from "react";

import { firstRetryMs, pause } from "../../live/page-reads";
import type { WebMessageKey } from "../../../messages";
import {
  isDroppedConnection,
  type ActionResult,
} from "../../shell/action-result";
import { networkResult } from "./network-result";

/** What a card says when its answer, its Undo or its Undo of Not me is cut off. */
export type HeldNote = "offline" | "late" | "lateNotMe" | "unknown";

const words = {
  offline: { kind: "pending", key: "web.requests.heldAnswer.offline" },
  late: { kind: "refused", key: "web.requests.heldAnswer.late" },
  lateNotMe: { kind: "refused", key: "web.requests.heldAnswer.lateNotMe" },
  unknown: { kind: "unknown", key: "web.requests.heldAnswer.unknown" },
} as const satisfies Record<
  HeldNote,
  { kind: WriteOutcome["kind"]; key: WebMessageKey }
>;

/** Every decision write settles into accepted, unknown, or refused. */
export type DecisionOutcome<R extends ActionResult<unknown>> =
  | { kind: "accepted"; value: Extract<R, { ok: true }>["value"] }
  | { kind: "unknown" }
  | { kind: "refused"; response: Exclude<R, { ok: true }> };

export function decisionOutcome<R extends ActionResult<unknown>>(
  result: R,
  lost = false,
): DecisionOutcome<R> {
  if (result.ok)
    return {
      kind: "accepted",
      value: result.value as Extract<R, { ok: true }>["value"],
    };
  if (lost || result.code === "unavailable") return { kind: "unknown" };
  return { kind: "refused", response: result as Exclude<R, { ok: true }> };
}

/** A send that left while online and then dropped may still have arrived. */
export async function answerResult<T extends ActionResult<unknown>>(
  send: () => Promise<T>,
) {
  const online = navigator.onLine;
  let lost = false;
  const result = await networkResult(() =>
    send().catch((error: unknown) => {
      lost = online && isDroppedConnection(error);
      throw error;
    }),
  );
  return { result, lost };
}

export function useHeldNotes() {
  const t = useTranslations();
  const [notes, setNotes] = useState<Readonly<Record<string, HeldNote>>>({});

  // Outlives the note: the words may be recorded, so nothing may call them unsent.
  const [lost, setLost] = useState<ReadonlySet<string>>(() => new Set());

  function note(key: string, value?: HeldNote) {
    if (value === "unknown") setLost((before) => new Set(before).add(key));
    setNotes((before) => {
      if (before[key] === value) return before;
      const others = Object.entries(before).filter(([id]) => id !== key);
      return Object.fromEntries(value ? [...others, [key, value]] : others);
    });
  }

  /**
   * Sends a held Undo until it gets through, or returns undefined once the count ends.
   * `send` keeps one idempotency key.
   */
  async function undo<T>(
    key: string,
    until: number,
    send: () => Promise<T>,
    late: "late" | "lateNotMe" = "late",
  ): Promise<T | undefined> {
    for (;;) {
      try {
        const answer = await send();
        note(key);
        return answer;
      } catch (error) {
        if (!isDroppedConnection(error)) {
          note(key);
          throw error;
        }
      }
      if (Date.now() >= until) break;
      note(key, "offline");
      await pause(Math.min(firstRetryMs(), until - Date.now()));
      if (Date.now() >= until) break;
    }
    note(key, late);
    return undefined;
  }

  return {
    notes,
    note,
    lost,
    outcome(key: string | undefined): WriteOutcome | undefined {
      const value = key === undefined ? undefined : notes[key];
      return (
        value && {
          kind: words[value].kind,
          message: t(words[value].key, { brand: t("brand") }),
        }
      );
    },
    undo,
    /** A new read ends the doubt, and drops late words where it shows the Undo got there. */
    read(
      answered: (key: string) => boolean,
      open = (key: string) => !answered(key),
      covered: (key: string) => boolean = () => true,
    ) {
      // A request read as still open never took the words that were sent.
      setLost((before) => {
        const kept = [...before].filter((key) => !open(key));
        return kept.length === before.size ? before : new Set(kept);
      });
      setNotes((before) => {
        const all = Object.entries(before);
        const kept = all.filter(
          ([key, value]) =>
            value === "offline" ||
            (value === "unknown" && !covered(key)) ||
            (value === "late" && answered(key)) ||
            (value === "lateNotMe" && !answered(key)),
        );
        return kept.length === all.length ? before : Object.fromEntries(kept);
      });
    },
  };
}
