"use client";

import { useEffect, useRef } from "react";

import type { VerifiedItemResponse } from "../../api/tasks";
import { newIdempotencyKey } from "../../shell/action-result";
import type { TaskRequestOutcome } from "../../views/spaces/tasks/task-page/use-task";
import { verifyTaskAction } from "../actions/task-review";
import { networkResult } from "./network-result";
import type { TaskSource } from "./task-session";

const checkUnavailable =
  "Lorebay couldn’t get the result of this check. Try again.";

const LINK_MAX_BYTES = 2048;

function classifyCheckInput(raw: string): {
  evidence?: string;
  note?: string;
} {
  const trimmed = raw.trim();
  if (!trimmed) return {};
  const parsed = URL.parse(trimmed);
  if (
    parsed &&
    trimmed === raw &&
    (parsed.protocol === "http:" || parsed.protocol === "https:") &&
    parsed.host &&
    !parsed.username &&
    !parsed.password &&
    new TextEncoder().encode(trimmed).byteLength <= LINK_MAX_BYTES
  ) {
    return { evidence: trimmed };
  }
  return { note: trimmed };
}

export type TaskCheckOutcome = TaskRequestOutcome & {
  latest?: boolean;
};

/** Records verification checks bound to the task, version and item key. */
export function useTaskReview(
  source: TaskSource,
  allowed: boolean,
  version: number,
  callbacks: {
    onVerified: (
      version: number,
      item: VerifiedItemResponse,
      verifiedCount: string,
    ) => void;
    onRefresh: () => void;
  },
) {
  const pending = useRef(false);
  const attempt = useRef<
    { signature: string; key: string; uncertain: boolean } | undefined
  >(undefined);
  const scope = `${source.task}:${String(version)}`;
  const activeScope = useRef(scope);
  useEffect(() => {
    activeScope.current = scope;
  }, [scope]);

  async function onTest(
    item: string,
    result: "passed" | "failed",
    raw: string,
    testedVersion: number,
  ): Promise<TaskCheckOutcome> {
    if (!allowed || testedVersion <= 0 || testedVersion !== version) {
      return {
        ok: false,
        error: "Checks can only be recorded on the latest saved result.",
      };
    }
    if (pending.current) {
      return { ok: false, error: checkUnavailable };
    }
    pending.current = true;
    const pass = result === "passed";
    const { evidence, note } = classifyCheckInput(raw);
    const signature = `${source.task}:${String(testedVersion)}:${item}:${result}:${evidence ?? ""}:${note ?? ""}`;
    if (
      !attempt.current ||
      !attempt.current.uncertain ||
      attempt.current.signature !== signature
    ) {
      attempt.current = {
        signature,
        key: newIdempotencyKey(),
        uncertain: false,
      };
    }
    const { key } = attempt.current;
    const callScope = `${source.task}:${String(testedVersion)}`;
    try {
      const answer = await networkResult(
        () =>
          verifyTaskAction({
            namespace: source.namespace,
            space: source.space,
            task: source.task,
            version: testedVersion,
            item,
            pass,
            ...(evidence !== undefined && { evidence }),
            ...(note !== undefined && { note }),
            idempotencyKey: key,
          }),
        checkUnavailable,
      );
      if (activeScope.current !== callScope) {
        return { ok: true };
      }
      if (!answer.ok) {
        if (answer.code === "unavailable") {
          attempt.current = { signature, key, uncertain: true };
          return { ok: false, error: answer.detail ?? checkUnavailable };
        }
        attempt.current = undefined;
        if (answer.code === "task.result_changed") {
          callbacks.onRefresh();
          return {
            ok: false,
            error:
              answer.detail ??
              "A newer result version was saved before this check.",
            latest: true,
          };
        }
        callbacks.onRefresh();
        return {
          ok: false,
          error:
            answer.detail ?? "Lorebay couldn’t save this check. Try again.",
        };
      }
      attempt.current = undefined;
      if (
        answer.value.task_id === source.task &&
        answer.value.version === testedVersion &&
        answer.value.item.key === item
      ) {
        callbacks.onVerified(
          testedVersion,
          answer.value.item,
          answer.value.verified_count,
        );
      }
      callbacks.onRefresh();
      return { ok: true };
    } catch {
      if (attempt.current?.signature === signature) {
        attempt.current.uncertain = true;
      }
      return { ok: false, error: checkUnavailable };
    } finally {
      pending.current = false;
    }
  }

  return { onTest };
}
