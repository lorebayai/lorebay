"use client";

import { useEffect, useRef, useState } from "react";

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
  const parsed = !/[\s\p{Cc}]/u.test(trimmed) ? URL.parse(trimmed) : null;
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

export type TaskCheckRecovery = {
  item: string;
  version: number;
  message: string;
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
  const [trackedTask, setTrackedTask] = useState(source.task);
  const [checkRecovery, setCheckRecovery] = useState<TaskCheckRecovery>();
  if (trackedTask !== source.task) {
    setTrackedTask(source.task);
    if (checkRecovery !== undefined) setCheckRecovery(undefined);
  }
  const scope = `${source.task}:${String(version)}`;
  const activeTask = useRef(source.task);
  const activeScope = useRef(scope);
  useEffect(() => {
    activeTask.current = source.task;
    activeScope.current = scope;
  }, [source.task, scope]);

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
    const callTask = source.task;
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
      if (activeTask.current !== callTask) {
        return { ok: false, error: checkUnavailable };
      }
      if (!answer.ok) {
        if (answer.code === "unavailable") {
          attempt.current = { signature, key, uncertain: true };
          return { ok: false, error: answer.detail ?? checkUnavailable };
        }
        attempt.current = undefined;
        if (answer.code === "task.result_changed") {
          const message =
            answer.detail ??
            "A newer result version was saved before this check.";
          setCheckRecovery({ item, version: testedVersion, message });
          return {
            ok: false,
            error: message,
            latest: true,
          };
        }
        if (activeScope.current !== callScope) {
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
      setCheckRecovery(undefined);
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

  return {
    onTest,
    checkRecovery,
    clearCheckRecovery: () => {
      setCheckRecovery(undefined);
    },
  };
}
