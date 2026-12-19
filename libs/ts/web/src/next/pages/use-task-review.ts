"use client";

import { useEffect, useRef, useState } from "react";

import type {
  TaskDeclineReason,
  TaskReturnTag,
  VerdictTaskResult,
  VerifiedItemResponse,
} from "../../api/tasks";
import { newIdempotencyKey } from "../../shell/action-result";
import type { DecisionDetails } from "../../views/spaces/requests/request";
import type { LiveTaskResultBinding } from "../../views/spaces/tasks/task-page/model";
import type {
  TaskRequestOutcome,
  Verdict,
} from "../../views/spaces/tasks/task-page/use-task";
import {
  decideTaskResultAction,
  verifyTaskAction,
} from "../actions/task-review";
import { networkResult } from "./network-result";
import { oneLine, type TaskSource } from "./task-session";

const checkUnavailable =
  "Lorebay couldn’t get the result of this check. Try again.";
const verdictUnavailable =
  "Lorebay couldn’t get the result of this verdict. Try again.";

const LINK_MAX_BYTES = 2048;

const RETURN_TAGS: Record<string, TaskReturnTag> = {
  incomplete: "incomplete",
  evidence: "needs_evidence",
  needs_evidence: "needs_evidence",
  errors: "has_errors",
  has_errors: "has_errors",
};

const DECLINE_REASONS: Record<string, TaskDeclineReason> = {
  duplicate: "duplicate",
  unneeded: "not_needed",
  not_needed: "not_needed",
  approach: "wrong_approach",
  wrong_approach: "wrong_approach",
};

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

function parseLatestVersionFromDetail(detail?: string): number | undefined {
  const match = detail?.match(/\bat v([1-9][0-9]*)\b/u);
  if (!match) return undefined;
  const parsed = Number(match[1]);
  return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : undefined;
}

export type TaskCheckOutcome = TaskRequestOutcome & {
  latest?: boolean;
};

export type TaskCheckRecovery = {
  item: string;
  version: number;
  message: string;
};

export type VerdictConflict = {
  kind: "already_decided" | "version_changed";
  message: string;
  latestVersion?: number;
  fromVersion?: number;
};

type ScopedVerdictState = {
  taskId: string;
  version: number;
  reviewRevision?: number;
  conflict?: VerdictConflict;
  error?: string;
};

const STATE_CHANGE_REFUSALS = new Set([
  "task.state_invalid",
  "access.role_not_allowed",
  "space.permission_required",
  "task.not_found",
]);

/** Records verification checks and result verdicts bound to task, version and revision. */
export function useTaskReview(
  source: TaskSource,
  allowedCheck: boolean,
  checkVersion: number,
  viewedVersion: number,
  callbacks: {
    liveResult?: LiveTaskResultBinding;
    onVerified: (
      version: number,
      item: VerifiedItemResponse,
      verifiedCount: string,
    ) => void;
    onVerdictApplied?: (verdict: VerdictTaskResult) => void;
    onVersionChanged?: (fromVersion: number) => void;
    onRefresh: () => void;
  },
) {
  const checkPending = useRef(false);
  const checkAttempt = useRef<
    { signature: string; key: string; uncertain: boolean } | undefined
  >(undefined);
  const [trackedTask, setTrackedTask] = useState(source.task);
  const [checkRecovery, setCheckRecovery] = useState<TaskCheckRecovery>();
  const checkScope = `${source.task}:${String(checkVersion)}`;
  const activeTask = useRef(source.task);
  const activeCheckScope = useRef(checkScope);
  useEffect(() => {
    activeTask.current = source.task;
    activeCheckScope.current = checkScope;
  }, [source.task, checkScope]);

  const verdictPendingRef = useRef(false);
  const [verdictPending, setVerdictPending] = useState(false);
  const [decidedNow, setDecidedNow] = useState(false);
  const [verdictState, setVerdictState] = useState<ScopedVerdictState>();
  if (trackedTask !== source.task) {
    setTrackedTask(source.task);
    if (checkRecovery !== undefined) setCheckRecovery(undefined);
    if (decidedNow) setDecidedNow(false);
    if (verdictState !== undefined) setVerdictState(undefined);
  }
  const verdictAttempt = useRef<
    { signature: string; key: string; uncertain: boolean } | undefined
  >(undefined);
  const verdictScope = callbacks.liveResult
    ? `${callbacks.liveResult.taskId}:${String(callbacks.liveResult.version)}:${String(callbacks.liveResult.reviewRevision)}`
    : `${source.task}:none`;
  const activeVerdictScope = useRef(verdictScope);
  useEffect(() => {
    activeVerdictScope.current = verdictScope;
  }, [verdictScope]);

  async function onTest(
    item: string,
    result: "passed" | "failed",
    raw: string,
    testedVersion: number,
  ): Promise<TaskCheckOutcome> {
    if (!allowedCheck || testedVersion <= 0 || testedVersion !== checkVersion) {
      return {
        ok: false,
        error: "Checks can only be recorded on the latest saved result.",
      };
    }
    if (checkPending.current) {
      return { ok: false, error: checkUnavailable };
    }
    checkPending.current = true;
    const pass = result === "passed";
    const { evidence, note } = classifyCheckInput(raw);
    const signature = `${source.task}:${String(testedVersion)}:${item}:${result}:${evidence ?? ""}:${note ?? ""}`;
    if (
      !checkAttempt.current ||
      !checkAttempt.current.uncertain ||
      checkAttempt.current.signature !== signature
    ) {
      checkAttempt.current = {
        signature,
        key: newIdempotencyKey(),
        uncertain: false,
      };
    }
    const { key } = checkAttempt.current;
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
          checkAttempt.current = { signature, key, uncertain: true };
          return { ok: false, error: answer.detail ?? checkUnavailable };
        }
        checkAttempt.current = undefined;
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
        if (activeCheckScope.current !== callScope) {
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
      checkAttempt.current = undefined;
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
      if (checkAttempt.current?.signature === signature) {
        checkAttempt.current.uncertain = true;
      }
      return { ok: false, error: checkUnavailable };
    } finally {
      checkPending.current = false;
    }
  }

  async function onVerdict(
    verdict: Verdict,
    submittedVersion: number,
    note?: string,
    details?: DecisionDetails,
    submittedRevision?: number,
  ): Promise<TaskRequestOutcome> {
    const binding = callbacks.liveResult;
    if (
      !binding ||
      binding.taskId !== source.task ||
      binding.version !== submittedVersion
    ) {
      return {
        ok: false,
        error: "Decisions apply only to the current Done version.",
      };
    }
    if (verdictPendingRef.current) {
      return { ok: false, error: verdictUnavailable };
    }

    const revision = submittedRevision ?? binding.reviewRevision;
    let payload:
      | { verdict: "accepted" }
      | { verdict: "changes"; reason: string; tag?: TaskReturnTag }
      | {
          verdict: "declined";
          declineReason: TaskDeclineReason;
          of?: string;
        };

    if (verdict === "accepted") {
      payload = { verdict: "accepted" };
    } else if (verdict === "changes") {
      const clean = oneLine(details?.reasonText ?? note ?? "");
      if (!clean) {
        const message = "Write what should change.";
        setVerdictState({
          taskId: source.task,
          version: submittedVersion,
          reviewRevision: revision,
          error: message,
        });
        return { ok: false, error: message };
      }
      const tag = details?.reasonChoice
        ? RETURN_TAGS[details.reasonChoice]
        : undefined;
      payload = { verdict: "changes", reason: clean, ...(tag && { tag }) };
    } else {
      const declineReason = details?.reasonChoice
        ? DECLINE_REASONS[details.reasonChoice]
        : undefined;
      if (!declineReason) {
        const message = "Choose why to decline this result.";
        setVerdictState({
          taskId: source.task,
          version: submittedVersion,
          reviewRevision: revision,
          error: message,
        });
        return { ok: false, error: message };
      }
      const of =
        declineReason === "duplicate"
          ? details?.reasonText?.trim().toUpperCase()
          : undefined;
      payload = { verdict: "declined", declineReason, ...(of && { of }) };
    }

    const signature = JSON.stringify([
      source.task,
      submittedVersion,
      revision,
      payload,
    ]);
    if (
      !verdictAttempt.current ||
      !verdictAttempt.current.uncertain ||
      verdictAttempt.current.signature !== signature
    ) {
      verdictAttempt.current = {
        signature,
        key: newIdempotencyKey(),
        uncertain: false,
      };
    }
    const { key } = verdictAttempt.current;
    const callTask = source.task;
    const callScope = `${binding.taskId}:${String(binding.version)}:${String(revision)}`;

    verdictPendingRef.current = true;
    setVerdictPending(true);
    setDecidedNow(false);
    setVerdictState((prior) =>
      prior?.conflict &&
      prior.taskId === callTask &&
      prior.version === submittedVersion
        ? {
            taskId: callTask,
            version: submittedVersion,
            reviewRevision: revision,
            conflict: prior.conflict,
          }
        : undefined,
    );

    try {
      const answer = await networkResult(
        () =>
          decideTaskResultAction({
            namespace: source.namespace,
            space: source.space,
            task: callTask,
            version: submittedVersion,
            reviewRevision: revision,
            idempotencyKey: key,
            ...payload,
          }),
        verdictUnavailable,
      );
      if (activeTask.current !== callTask) {
        return { ok: false, error: verdictUnavailable };
      }
      if (!answer.ok) {
        if (answer.code === "request.already_decided") {
          verdictAttempt.current = undefined;
          const message =
            answer.detail ??
            "Nothing new was recorded. Another reviewer already decided this result.";
          setVerdictState({
            taskId: callTask,
            version: submittedVersion,
            conflict: {
              kind: "already_decided",
              message,
              fromVersion: submittedVersion,
            },
          });
          setDecidedNow(true);
          callbacks.onRefresh();
          return { ok: false, error: message, conflict: "already_decided" };
        }
        if (answer.code === "request.version_changed") {
          verdictAttempt.current = undefined;
          const message =
            answer.detail ??
            "Nothing was recorded. A newer result version is available.";
          const latestVersion = parseLatestVersionFromDetail(answer.detail);
          setVerdictState({
            taskId: callTask,
            version: submittedVersion,
            conflict: {
              kind: "version_changed",
              message,
              latestVersion,
              fromVersion: submittedVersion,
            },
          });
          callbacks.onVersionChanged?.(submittedVersion);
          callbacks.onRefresh();
          return { ok: false, error: message, conflict: "version_changed" };
        }
        if (answer.code === "unavailable") {
          verdictAttempt.current =
            activeVerdictScope.current === callScope
              ? { signature, key, uncertain: true }
              : undefined;
          const message = answer.detail ?? verdictUnavailable;
          setVerdictState({
            taskId: callTask,
            version: submittedVersion,
            reviewRevision: revision,
            error: message,
          });
          return { ok: false, error: message };
        }
        verdictAttempt.current = undefined;
        const message =
          answer.detail ?? "Lorebay couldn’t save this verdict. Try again.";
        setVerdictState({
          taskId: callTask,
          version: submittedVersion,
          reviewRevision: revision,
          error: message,
        });
        if (STATE_CHANGE_REFUSALS.has(answer.code)) {
          callbacks.onRefresh();
        }
        return { ok: false, error: message };
      }
      verdictAttempt.current = undefined;
      setVerdictState(undefined);
      setDecidedNow(true);
      if (
        answer.value.task_id === callTask &&
        answer.value.version === submittedVersion
      ) {
        callbacks.onVerdictApplied?.(answer.value);
      }
      callbacks.onRefresh();
      return { ok: true };
    } catch {
      if (activeTask.current !== callTask) {
        return { ok: false, error: verdictUnavailable };
      }
      if (
        activeVerdictScope.current === callScope &&
        verdictAttempt.current?.signature === signature
      ) {
        verdictAttempt.current.uncertain = true;
      }
      setVerdictState({
        taskId: callTask,
        version: submittedVersion,
        reviewRevision: revision,
        error: verdictUnavailable,
      });
      return { ok: false, error: verdictUnavailable };
    } finally {
      verdictPendingRef.current = false;
      setVerdictPending(false);
    }
  }

  const currentRevision = callbacks.liveResult?.reviewRevision;
  const activeConflict =
    verdictState?.taskId === source.task &&
    verdictState.version === viewedVersion
      ? verdictState.conflict
      : undefined;
  const activeError =
    verdictState?.taskId === source.task &&
    verdictState.version === viewedVersion &&
    verdictState.reviewRevision === currentRevision
      ? verdictState.error
      : undefined;

  return {
    onTest,
    checkRecovery,
    clearCheckRecovery: () => {
      setCheckRecovery(undefined);
    },
    onVerdict,
    pendingVerdict: verdictPending,
    decidedNow,
    clearDecidedNow: () => {
      setDecidedNow(false);
    },
    conflict: activeConflict,
    decisionError: activeError,
    clearError: () => {
      setVerdictState((prior) =>
        prior?.conflict
          ? {
              taskId: prior.taskId,
              version: prior.version,
              reviewRevision: prior.reviewRevision,
              conflict: prior.conflict,
            }
          : undefined,
      );
    },
    clearConflict: () => {
      setVerdictState(undefined);
    },
  };
}
