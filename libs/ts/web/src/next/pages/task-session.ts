"use client";

import {
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import type { z } from "zod";

import {
  readTaskOutline,
  taskResultPage,
  type TaskCheckpoint,
  type TaskDetail,
  type TaskResultVersion,
} from "../../api/tasks";
import { newIdempotencyKey } from "../../shell/action-result";
import type { Ask } from "../../views/spaces/tasks/task-page/model";
import type { TaskPageViewProps } from "../../views/spaces/tasks/task-page/task-page-view";
import type {
  AnswerRecord,
  TaskAnswer,
  TaskApproval,
  TaskRequestOutcome,
} from "../../views/spaces/tasks/task-page/use-task";
import {
  answerTaskRequestAction,
  cancelTaskAction,
  decideTaskApprovalAction,
} from "../actions/task";
import { networkResult } from "./network-result";

/** The task whose record the browser reads and changes. */
export interface TaskSource {
  webBase: string;
  namespace: string;
  space: string;
  task: string;
}

async function readPage<Page extends z.ZodType>(
  { webBase, ...address }: TaskSource,
  record: "task-outline" | "task-results",
  schema: Page,
  cursor: string | undefined,
): Promise<z.output<Page>> {
  const url = new URL(`${webBase.replace(/\/+$/u, "")}/web/${record}`);
  url.search = new URLSearchParams({
    ...address,
    ...(cursor && { cursor }),
  }).toString();
  const response = await fetch(url);
  if (!response.ok) throw new Error("Couldn’t read the task’s record.");
  return schema.parse(await response.json());
}

type OutlineRead = {
  first: NonNullable<TaskDetail["outline"]>;
  total: number;
  rows: readonly TaskCheckpoint[];
  cursor: string | null;
};

function withCheckpoints(
  rows: readonly TaskCheckpoint[],
  added: readonly TaskCheckpoint[],
) {
  const ids = new Set(rows.map(({ id }) => id));
  return [...rows, ...added.filter(({ id }) => !ids.has(id))];
}

/** Where to read next: past the first page again when the last page came before newer checkpoints. */
function nextCursor(
  cursor: string | null,
  { first, total, rows }: Omit<OutlineRead, "cursor">,
) {
  return cursor ?? (rows.length < total ? first.next_cursor : null);
}

/** Keeps the checkpoints already read when the page's first ones are read again. */
function refreshedOutline(
  read: OutlineRead,
  first: OutlineRead["first"],
  total: number,
): OutlineRead {
  const rows = withCheckpoints(first.items, read.rows);
  const deeper = rows.length > first.items.length ? read.cursor : null;
  const outline = { first, total, rows };
  return { ...outline, cursor: nextCursor(deeper, outline) };
}

export function useTaskOutline(
  source: TaskSource,
  task: TaskDetail,
  setChapter: Dispatch<SetStateAction<number | undefined>>,
) {
  const first = task.outline ?? { items: [], next_cursor: null };
  const [stored, setRead] = useState<OutlineRead>({
    first,
    total: task.checkpoint_count,
    rows: first.items,
    cursor: first.next_cursor,
  });
  const [status, setStatus] = useState<"idle" | "loading" | "failed">("idle");
  const pending = useRef(false);
  const read =
    task.outline && task.outline !== stored.first
      ? refreshedOutline(stored, task.outline, task.checkpoint_count)
      : stored;
  if (read !== stored) setRead(read);

  async function onMore() {
    if (read.cursor === null || pending.current) return;
    pending.current = true;
    setStatus("loading");
    const last = read.rows.at(-1)?.chapter;
    try {
      let cursor: string | null = read.cursor;
      let added: readonly TaskCheckpoint[] = [];
      while (cursor !== null && !added.length) {
        const page: OutlineRead["first"] = await readPage(
          source,
          "task-outline",
          readTaskOutline.answer,
          cursor,
        );
        added = withCheckpoints(read.rows, page.items).slice(read.rows.length);
        cursor = page.next_cursor;
      }
      setRead(({ first, total, rows }) => {
        const outline = { first, total, rows: withCheckpoints(rows, added) };
        return { ...outline, cursor: nextCursor(cursor, outline) };
      });
      setStatus("idle");
      const next = added[0]?.chapter;
      // Only a reader still on the last chapter read moves to the next one.
      if (last !== undefined && next !== undefined)
        setChapter((current) => (current === last ? next : current));
    } catch {
      setStatus("failed");
    } finally {
      pending.current = false;
    }
  }

  const historyPage: TaskPageViewProps["historyPage"] = {
    total: task.checkpoint_count,
    hasMore: read.cursor !== null,
    loading: status === "loading",
    error: status === "failed" ? "Couldn’t load more checkpoints." : undefined,
    onMore: () => {
      void onMore();
    },
  };
  return { checkpoints: read.rows, historyPage };
}

type ResultsRead = {
  rows: readonly TaskResultVersion[];
  /** Undefined before the first page, null after the last. */
  cursor?: string | null;
};

export function useResultVersions(source: TaskSource, task: TaskDetail) {
  const newest = task.result_version;
  const [chosen, setChosen] = useState<number>();
  const [read, setRead] = useState<ResultsRead>({ rows: [] });
  const [loading, setLoading] = useState<number>();
  const [failure, setFailure] = useState<{ version: number; words: string }>();
  const pending = useRef(false);
  const older = read.rows.find(({ version }) => version === chosen);

  async function onChoose(version: number) {
    if (pending.current) return;
    setFailure(undefined);
    if (version === newest) {
      setChosen(undefined);
      return;
    }
    if (read.rows.some((row) => row.version === version)) {
      setChosen(version);
      return;
    }
    pending.current = true;
    setLoading(version);
    let { rows, cursor } = read;
    const oldest = rows.at(-1)?.version;
    // Versions saved since the last read come before its cursor, so read from the newest again.
    let next =
      oldest !== undefined && version > oldest
        ? undefined
        : (cursor ?? undefined);
    try {
      for (;;) {
        const page = await readPage(
          source,
          "task-results",
          taskResultPage,
          next,
        );
        const added = new Map(
          [...rows, ...page.items].map((row) => [row.version, row]),
        );
        rows = [...added.values()].sort((a, b) => b.version - a.version);
        if (page.items.at(-1)?.version === rows.at(-1)?.version)
          cursor = page.next_cursor;
        setRead({ rows, cursor });
        if (rows.some((row) => row.version === version)) {
          setChosen(version);
          break;
        }
        if (page.next_cursor === null) {
          setFailure({
            version,
            words: `Couldn’t find version ${String(version)}.`,
          });
          break;
        }
        next = page.next_cursor;
      }
    } catch {
      setFailure({
        version,
        words: `Couldn’t load version ${String(version)}.`,
      });
    } finally {
      pending.current = false;
      setLoading(undefined);
    }
  }

  const versionPage: TaskPageViewProps["versionPage"] = {
    loading,
    error: failure?.words,
    onRetry: () => {
      if (failure) void onChoose(failure.version);
    },
  };
  return {
    version: older?.version ?? newest,
    result: older?.result ?? task.result,
    versionPage,
    onVersionChange: (version: number) => {
      void onChoose(version);
    },
  };
}

/** The server takes a reason of one line. */
function oneLine(reason: string) {
  return reason.trim().replaceAll(/\s*[\r\n]\s*/gu, " ");
}

const cancelUnavailable =
  "Lorebay couldn’t get the result of this change. Try again.";

/** Refusals by the task's own state, which no other reason changes. */
const stateRefusals: ReadonlySet<string> = new Set([
  "task.claim_lapsed",
  "task.not_abandoned",
  "task.not_holder",
  "task.state_invalid",
]);

export function useTaskCancel(
  source: TaskSource,
  allowed: boolean,
  onAnswer: (canceled?: TaskDetail) => void,
) {
  const [open, setOpen] = useState(false);
  const [answer, setAnswer] = useState<{
    pending: boolean;
    preview?: string;
    error?: string;
    refused?: boolean;
  }>();
  const attempt = useRef<
    { reason: string; confirm: boolean; key: string } | undefined
  >(undefined);
  const pending = useRef(false);
  // An answer needs the dialog, even after the reader may no longer cancel.
  const held = open && answer !== undefined;
  if (open && !allowed && !held) setOpen(false);

  async function onCancel(typed: string) {
    if (pending.current) return;
    pending.current = true;
    const preview = answer?.preview;
    const confirm = preview !== undefined;
    setAnswer({ pending: true, preview });
    const reason = oneLine(typed);
    if (
      attempt.current?.reason !== reason ||
      attempt.current.confirm !== confirm
    )
      attempt.current = { reason, confirm, key: newIdempotencyKey() };
    const { key } = attempt.current;
    const { namespace, space, task } = source;
    try {
      const result = await networkResult(
        () =>
          cancelTaskAction({
            namespace,
            space,
            task,
            reason,
            ...(confirm && { confirm }),
            idempotencyKey: key,
          }),
        cancelUnavailable,
      );
      if (result.ok) {
        attempt.current = undefined;
        if (result.value.kind === "preview") {
          setAnswer({ pending: false, preview: result.value.words });
          return;
        }
        setOpen(false);
        onAnswer(result.value.task);
        return;
      }
      const error = result.detail ?? "Lorebay couldn’t cancel this task.";
      // Without an answer the task may be canceled, so a retry repeats the same call.
      if (result.code === "unavailable") {
        setAnswer({ pending: false, preview, error });
        return;
      }
      attempt.current = undefined;
      const refused = stateRefusals.has(result.code);
      setAnswer({
        pending: false,
        ...(refused && preview !== undefined && { preview }),
        error,
        refused,
      });
      onAnswer();
    } catch (error) {
      setAnswer({ pending: false, preview, error: cancelUnavailable });
      throw error;
    } finally {
      pending.current = false;
    }
  }

  return {
    open,
    held,
    pending: answer?.pending ?? false,
    preview: answer?.preview,
    error: answer?.error,
    refused: answer?.refused,
    setOpen: (next: boolean) => {
      setOpen(next);
      // A closing dialog still shows its last answer, so only opening clears it.
      if (next) setAnswer(undefined);
      // Without an answer the task may be canceled.
      else if (attempt.current?.confirm) onAnswer();
    },
    onCancel: (reason: string) => {
      void onCancel(reason);
    },
  };
}

const requestUnavailable =
  "Lorebay couldn’t get the result of this change. Try again.";

type HoldDeadline = {
  key: string;
  due: number;
  delayMs?: number;
};

type DecisionState = {
  answer: AnswerRecord | null;
  syncedKey: string | undefined;
  hold?: HoldDeadline;
};

function answerSyncKey(answer: AnswerRecord | null) {
  return answer
    ? `${answer.id}:${String(answer.requestVersion ?? "")}:${answer.optionId ?? ""}`
    : undefined;
}

function holdDeadline(
  answer: AnswerRecord | null,
  referenceNow?: number,
): HoldDeadline | undefined {
  if (!answer || answer.due === undefined) return undefined;
  return {
    key: `${answerSyncKey(answer) ?? ""}:${String(answer.due)}`,
    due: answer.due,
    delayMs:
      referenceNow !== undefined
        ? Math.max(0, answer.due - referenceNow)
        : undefined,
  };
}

function initialDecisionState(
  initialAnswer: AnswerRecord | null,
  serverNow?: number,
): DecisionState {
  return {
    answer: initialAnswer,
    syncedKey: answerSyncKey(initialAnswer),
    hold: holdDeadline(initialAnswer, serverNow),
  };
}

export function useTaskDecision(
  source: Pick<TaskSource, "namespace" | "space">,
  allowed: boolean,
  initialAnswer: AnswerRecord | null,
  onDone: () => void,
  serverNow?: number,
) {
  const [state, setState] = useState<DecisionState>(() =>
    initialDecisionState(initialAnswer, serverNow),
  );
  const pending = useRef(false);

  const nextSyncedKey = answerSyncKey(initialAnswer);
  if (nextSyncedKey !== state.syncedKey) {
    setState(initialDecisionState(initialAnswer, serverNow));
  }

  const refreshAtDeadline = useEffectEvent(() => {
    onDone();
  });
  const activeHold = state.hold;

  useEffect(() => {
    if (!activeHold) return;
    const delay =
      activeHold.delayMs ?? Math.max(0, activeHold.due - Date.now());
    const timer = setTimeout(() => {
      setState((current) =>
        current.hold?.key === activeHold.key && current.answer
          ? {
              ...current,
              answer: { ...current.answer, due: undefined },
              hold: undefined,
            }
          : current,
      );
      refreshAtDeadline();
    }, delay);
    return () => {
      clearTimeout(timer);
    };
  }, [activeHold]);

  async function answer(
    ask: Ask,
    input: TaskAnswer,
    channel: string,
  ): Promise<TaskRequestOutcome> {
    const version = ask.version;
    if (!allowed || pending.current || !version)
      return { ok: false, error: requestUnavailable };
    pending.current = true;
    const optionId = "optionId" in input ? input.optionId : undefined;
    const words =
      "text" in input
        ? input.text.trim()
        : ask.options?.find(({ id }) => id === optionId)?.label;
    if (!words) {
      pending.current = false;
      return { ok: false, error: requestUnavailable };
    }
    try {
      const result = await networkResult(
        () =>
          answerTaskRequestAction({
            namespace: source.namespace,
            space: source.space,
            request: ask.id,
            version,
            ...(optionId !== undefined
              ? { option: optionId }
              : { text: words }),
            idempotencyKey: newIdempotencyKey(),
          }),
        requestUnavailable,
      );
      if (!result.ok) {
        if (result.code !== "unavailable") onDone();
        return {
          ok: false,
          code: result.code,
          error:
            result.detail ?? "Lorebay couldn’t save this answer. Try again.",
        };
      }
      const hold = result.value.hold;
      if (hold && hold.kind === "pick" && hold.state === "beaten") {
        onDone();
        return {
          ok: false,
          code: "request.already_decided",
          error: hold.beaten_by
            ? `Already answered by ${hold.beaten_by.by.name}.`
            : "This request was already answered.",
        };
      }
      const remaining =
        hold && hold.kind === "pick" && hold.state === "held"
          ? Math.max(
              0,
              Date.parse(hold.deadline) - Date.parse(hold.server_time),
            )
          : undefined;
      const now = Date.now();
      const due = remaining !== undefined ? now + remaining : undefined;
      const nextAnswer: AnswerRecord = {
        id: ask.id,
        taskId: ask.taskId,
        spaceId: ask.spaceId,
        requestVersion: version,
        optionId,
        words,
        date: "just now",
        due,
        channel,
      };
      setState((current) => ({
        ...current,
        answer: nextAnswer,
        hold: holdDeadline(nextAnswer, now),
      }));
      onDone();
      return { ok: true };
    } catch {
      return { ok: false, error: requestUnavailable };
    } finally {
      pending.current = false;
    }
  }

  async function undo(
    ask: Ask,
    record: AnswerRecord,
  ): Promise<TaskRequestOutcome> {
    const version = record.requestVersion ?? ask.version;
    if (!allowed || pending.current || !version)
      return { ok: false, error: requestUnavailable };
    pending.current = true;
    try {
      const result = await networkResult(
        () =>
          answerTaskRequestAction({
            namespace: source.namespace,
            space: source.space,
            request: ask.id,
            version,
            undo: true,
            idempotencyKey: newIdempotencyKey(),
          }),
        requestUnavailable,
      );
      if (!result.ok) {
        if (result.code !== "unavailable") onDone();
        return {
          ok: false,
          code: result.code,
          error:
            result.detail ?? "Lorebay couldn’t undo this answer. Try again.",
        };
      }
      setState((current) => ({ ...current, answer: null, hold: undefined }));
      onDone();
      return { ok: true };
    } catch {
      return { ok: false, error: requestUnavailable };
    } finally {
      pending.current = false;
    }
  }

  async function approve(
    ask: Ask,
    decision: TaskApproval,
  ): Promise<TaskRequestOutcome> {
    if (!allowed || pending.current)
      return { ok: false, error: requestUnavailable };
    pending.current = true;
    try {
      const result = await networkResult(
        () =>
          decideTaskApprovalAction({
            namespace: source.namespace,
            space: source.space,
            request: ask.id,
            operation: decision.operation,
            version: decision.version,
            reason: "reason" in decision ? decision.reason : undefined,
            idempotencyKey: newIdempotencyKey(),
          }),
        requestUnavailable,
      );
      if (!result.ok) {
        if (result.code !== "unavailable") onDone();
        return {
          ok: false,
          code: result.code,
          error:
            result.detail ?? "Lorebay couldn’t save this decision. Try again.",
        };
      }
      const nextAnswer: AnswerRecord = {
        id: ask.id,
        taskId: ask.taskId,
        spaceId: ask.spaceId,
        requestVersion: decision.version,
        words:
          decision.operation === "approve_request" ? "Approved" : "Declined",
        date: "just now",
        channel: "on the web",
      };
      setState((current) => ({
        ...current,
        answer: nextAnswer,
        hold: undefined,
      }));
      onDone();
      return { ok: true };
    } catch {
      return { ok: false, error: requestUnavailable };
    } finally {
      pending.current = false;
    }
  }

  return {
    answerRecord: state.answer,
    onAnswer: (ask: Ask, input: TaskAnswer, channel: string) =>
      answer(ask, input, channel),
    onUndoAnswer: (ask: Ask, record: AnswerRecord) => undo(ask, record),
    onApproval: (ask: Ask, decision: TaskApproval) => approve(ask, decision),
  };
}
