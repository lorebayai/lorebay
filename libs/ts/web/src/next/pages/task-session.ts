"use client";

import { useTranslations } from "#translator";
import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import type { z } from "zod";

import {
  taskOutlinePage,
  taskResultPage,
  type TaskCheckpoint,
  type TaskDetail,
  type TaskResult,
  type TaskResultVersion,
  type VerifiedItemResponse,
} from "../../api/tasks";
import { newIdempotencyKey } from "../../shell/action-result";
import type { Ask } from "../../views/spaces/tasks/task-page/model";
import type { TaskPageViewProps } from "../../views/spaces/tasks/task-page/task-page-view";
import type {
  AnswerRecord,
  ResultChoice,
  TaskAnswer,
  TaskApproval,
  TaskRequestOutcome,
} from "../../views/spaces/tasks/task-page/use-task";
import {
  answerTaskRequestAction,
  cancelTaskAction,
  decideTaskApprovalAction,
  fileTaskAction,
} from "../actions/task";
import type { InitialHold } from "./task-projection";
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
  const response = await fetch(url, { cache: "no-store" });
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
          taskOutlinePage,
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
  scope: string;
  rows: readonly TaskResultVersion[];
  /** Undefined before the first page, null after the last. */
  cursor?: string | null;
  firstLoaded: boolean;
  stale: boolean;
};

type VerifiedPatch = {
  key: string;
  items: ReadonlyMap<string, VerifiedItemResponse>;
  verifiedCount?: string;
};

function mergeResultRows(
  current: readonly TaskResultVersion[],
  added: readonly TaskResultVersion[],
) {
  const byVersion = new Map<number, TaskResultVersion>();
  for (const row of current) byVersion.set(row.version, row);
  for (const row of added) byVersion.set(row.version, row);
  return [...byVersion.values()].sort((a, b) => b.version - a.version);
}

function choiceDate(at: string): string | undefined {
  const date = new Date(at);
  if (Number.isNaN(date.getTime())) return undefined;
  return new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    timeZone: "UTC",
  }).format(date);
}

export function resultChoices(
  task: TaskDetail,
  rows: readonly TaskResultVersion[] = [],
): ResultChoice[] {
  if (task.state === "planned" || task.result_version === 0) return [];
  const saved: ResultChoice[] = Array.from(
    { length: task.result_version },
    (_, index) => {
      const version = task.result_version - index;
      const row = rows.find(({ version: loaded }) => loaded === version);
      return {
        key: `saved:${String(version)}`,
        label:
          version >= 2
            ? `Attempt ${String(version)} · Version ${String(version)}`
            : `Version ${String(version)}`,
        version,
        attempt: version,
        kind: "saved",
        ...(row?.review_words
          ? { review: row.review_words, date: choiceDate(row.created_at) }
          : {}),
      };
    },
  );
  if (task.state !== "done") {
    return [
      {
        key: "current",
        label: `Attempt ${String(task.attempt)} · Current`,
        version: 0,
        attempt: task.attempt,
        kind: "current",
      },
      ...saved,
    ];
  }
  return saved;
}

export function useResultVersions(
  source: TaskSource,
  task: TaskDetail,
  tab: TaskPageViewProps["tab"] = "result",
) {
  const newest = task.result_version;
  const scope = `${task.task_id}:${String(newest)}`;
  const [chosen, setChosen] = useState<number>();
  const [read, setRead] = useState<ResultsRead>({
    scope: task.task_id,
    rows: [],
    firstLoaded: false,
    stale: false,
  });
  const choices = resultChoices(task, read.rows);
  const [loading, setLoading] = useState<number>();
  const [failure, setFailure] = useState<{ version: number; words: string }>();
  const [moreStatus, setMoreStatus] = useState<"idle" | "loading" | "failed">(
    "idle",
  );
  const [moreError, setMoreError] = useState<string>();
  const [verifiedPatch, setVerifiedPatch] = useState<VerifiedPatch>();
  const [tracked, setTracked] = useState({ task, generation: 0 });
  const [followLatest, setFollowLatest] = useState(false);
  const inFlight = useRef<{ seq: number; scope: string } | null>(null);
  const seqRef = useRef(tracked.generation);
  const activeScopeRef = useRef(scope);

  if (tracked.task !== task) {
    setTracked({ task, generation: tracked.generation + 1 });
    if (read.scope !== task.task_id) {
      setChosen(undefined);
      setFollowLatest(false);
      setRead({
        scope: task.task_id,
        rows: [],
        firstLoaded: false,
        stale: false,
      });
      setLoading(undefined);
      setFailure(undefined);
      setMoreStatus("idle");
      setMoreError(undefined);
      setVerifiedPatch(undefined);
    } else {
      // Server refresh invalidates cached checks, verdicts, and prior request spinners.
      setLoading(undefined);
      setFailure(undefined);
      setMoreStatus("idle");
      setMoreError(undefined);
      setVerifiedPatch(undefined);
      if (followLatest) {
        setFollowLatest(false);
        if (task.state === "done") {
          setChosen(undefined);
        } else if (task.result_version > 0) {
          setChosen(task.result_version);
        }
      }
      if (!read.stale || read.firstLoaded) {
        setRead((prior) =>
          prior.stale && !prior.firstLoaded
            ? prior
            : { ...prior, stale: true, firstLoaded: false },
        );
      }
    }
  }

  useLayoutEffect(() => {
    seqRef.current = tracked.generation;
    activeScopeRef.current = scope;
  }, [tracked.generation, scope]);

  function isPending() {
    return (
      inFlight.current !== null &&
      inFlight.current.seq === seqRef.current &&
      inFlight.current.scope === activeScopeRef.current
    );
  }

  const preferFreshDone =
    task.state === "done" && (chosen === undefined || chosen === newest);
  const chosenSavedVersion = preferFreshDone ? undefined : chosen;
  const rawChosenRow =
    chosenSavedVersion === undefined ||
    read.stale ||
    loading !== undefined ||
    failure?.version === chosenSavedVersion
      ? undefined
      : read.rows.find(({ version }) => version === chosenSavedVersion);

  function applyRowVerifiedPatch(
    row: TaskResultVersion | undefined,
  ): TaskResultVersion | undefined {
    if (
      !row ||
      !verifiedPatch ||
      verifiedPatch.key !== `${scope}:${String(row.version)}`
    )
      return row;
    return {
      ...row,
      result: {
        ...row.result,
        verified_count:
          verifiedPatch.verifiedCount ?? row.result.verified_count,
        verified: row.result.verified.map(
          (entry) => verifiedPatch.items.get(entry.key) ?? entry,
        ),
      },
    };
  }

  function applyCurrentVerifiedPatch(
    current: TaskResult | null,
  ): TaskResult | null {
    if (
      !current ||
      !verifiedPatch ||
      verifiedPatch.key !== `${scope}:${String(newest)}`
    )
      return current;
    return {
      ...current,
      verified_count: verifiedPatch.verifiedCount ?? current.verified_count,
      verified: current.verified.map(
        (entry) => verifiedPatch.items.get(entry.key) ?? entry,
      ),
    };
  }

  const selectedRow = applyRowVerifiedPatch(rawChosenRow);

  async function fetchVersionPage(
    cursor: string | undefined,
  ): Promise<z.output<typeof taskResultPage> | undefined> {
    const callSeq = seqRef.current;
    const callScope = activeScopeRef.current;
    const page = await readPage(source, "task-results", taskResultPage, cursor);
    if (callSeq !== seqRef.current || callScope !== activeScopeRef.current)
      return undefined;
    return page;
  }

  async function loadFirstPage() {
    if (isPending()) return;
    const callSeq = seqRef.current;
    const callScope = activeScopeRef.current;
    inFlight.current = { seq: callSeq, scope: callScope };
    setMoreStatus("loading");
    setMoreError(undefined);
    try {
      const page = await fetchVersionPage(undefined);
      if (!page) return;
      setRead((prior) => ({
        scope: task.task_id,
        rows: prior.stale
          ? mergeResultRows([], page.items)
          : mergeResultRows(prior.rows, page.items),
        cursor: page.next_cursor,
        firstLoaded: true,
        stale: false,
      }));
      setMoreStatus("idle");
    } catch {
      if (callSeq !== seqRef.current || callScope !== activeScopeRef.current)
        return;
      setMoreStatus("failed");
      setMoreError("Couldn’t load earlier verdicts.");
    } finally {
      if (callSeq === seqRef.current && callScope === activeScopeRef.current) {
        inFlight.current = null;
      }
    }
  }

  async function loadMore() {
    if (isPending() || read.cursor === null) return;
    if (!read.firstLoaded || read.cursor === undefined) {
      await loadFirstPage();
      return;
    }
    const callSeq = seqRef.current;
    const callScope = activeScopeRef.current;
    inFlight.current = { seq: callSeq, scope: callScope };
    setMoreStatus("loading");
    setMoreError(undefined);
    try {
      const page = await fetchVersionPage(read.cursor);
      if (!page) return;
      setRead((prior) => ({
        scope: task.task_id,
        rows: mergeResultRows(prior.rows, page.items),
        cursor: page.next_cursor,
        firstLoaded: true,
        stale: false,
      }));
      setMoreStatus("idle");
    } catch {
      if (callSeq !== seqRef.current || callScope !== activeScopeRef.current)
        return;
      setMoreStatus("failed");
      setMoreError("Couldn’t load more verdicts.");
    } finally {
      if (callSeq === seqRef.current && callScope === activeScopeRef.current) {
        inFlight.current = null;
      }
    }
  }

  async function onChoose(version: number | "current") {
    if (isPending()) return;
    setFailure(undefined);
    if (version === "current") {
      setChosen(undefined);
      return;
    }
    if (task.state === "done" && version === newest) {
      setChosen(undefined);
      return;
    }
    const callSeq = seqRef.current;
    const callScope = activeScopeRef.current;
    inFlight.current = { seq: callSeq, scope: callScope };
    setChosen(version);
    setLoading(version);
    let rows: readonly TaskResultVersion[] = [];
    let next: string | undefined;
    try {
      for (;;) {
        const page = await fetchVersionPage(next);
        if (!page) return;
        rows = mergeResultRows(rows, page.items);
        if (rows.some((row) => row.version === version)) {
          setRead({
            scope: task.task_id,
            rows,
            cursor: page.next_cursor,
            firstLoaded: true,
            stale: false,
          });
          break;
        }
        if (page.next_cursor === null) {
          setRead({
            scope: task.task_id,
            rows,
            cursor: null,
            firstLoaded: true,
            stale: false,
          });
          setFailure({
            version,
            words: `Couldn’t find version ${String(version)}.`,
          });
          break;
        }
        next = page.next_cursor;
      }
    } catch {
      if (callSeq !== seqRef.current || callScope !== activeScopeRef.current)
        return;
      setFailure({
        version,
        words: `Couldn’t load version ${String(version)}.`,
      });
    } finally {
      if (callSeq === seqRef.current && callScope === activeScopeRef.current) {
        inFlight.current = null;
        setLoading(undefined);
      }
    }
  }

  const refreshHistoryOnDetails = useEffectEvent(() => {
    void loadFirstPage();
  });

  const reloadChosenOnRefresh = useEffectEvent((target: number) => {
    void onChoose(target);
  });

  const hasEarlierHistory = task.state === "done" ? newest > 1 : newest >= 1;

  useEffect(() => {
    if (
      tab !== "details" ||
      !hasEarlierHistory ||
      read.firstLoaded ||
      (chosenSavedVersion !== undefined && read.stale)
    )
      return;
    let cancelled = false;
    void Promise.resolve().then(() => {
      if (!cancelled) refreshHistoryOnDetails();
    });
    return () => {
      cancelled = true;
    };
  }, [
    tab,
    hasEarlierHistory,
    read.firstLoaded,
    chosenSavedVersion,
    read.stale,
    tracked.generation,
  ]);

  useEffect(() => {
    if (chosenSavedVersion === undefined || !read.stale) return;
    let cancelled = false;
    void Promise.resolve().then(() => {
      if (!cancelled) reloadChosenOnRefresh(chosenSavedVersion);
    });
    return () => {
      cancelled = true;
    };
  }, [chosenSavedVersion, read.stale, tracked.generation]);

  function applyVerifiedItem(
    version: number,
    item: VerifiedItemResponse,
    verifiedCount: string,
  ) {
    const patchKey = `${scope}:${String(version)}`;
    setVerifiedPatch((prior) => {
      const nextMap =
        prior && prior.key === patchKey ? new Map(prior.items) : new Map();
      nextMap.set(item.key, item);
      return { key: patchKey, items: nextMap, verifiedCount };
    });
    setRead((prior) => ({
      ...prior,
      rows: prior.rows.map((row) =>
        row.version !== version
          ? row
          : {
              ...row,
              result: {
                ...row.result,
                verified_count: verifiedCount,
                verified: row.result.verified.map((existing) =>
                  existing.key === item.key ? item : existing,
                ),
              },
            },
      ),
    }));
  }

  const selectedChoice =
    chosenSavedVersion !== undefined
      ? `saved:${String(chosenSavedVersion)}`
      : task.state === "done"
        ? newest > 0
          ? `saved:${String(newest)}`
          : undefined
        : choices[0]?.key;

  const versionPage: TaskPageViewProps["versionPage"] = {
    loading,
    error: failure?.words,
    onRetry: () => {
      if (failure) void onChoose(failure.version);
    },
  };

  const resultsPage: TaskPageViewProps["resultsPage"] = hasEarlierHistory
    ? {
        hasMore: Boolean(read.cursor),
        loading: moreStatus === "loading",
        error: moreError,
        onMore: () => {
          void loadMore();
        },
        onRetry: () => {
          if (read.firstLoaded) void loadMore();
          else void loadFirstPage();
        },
      }
    : undefined;

  return {
    version: chosenSavedVersion ?? (task.state === "done" ? newest : 0),
    selectedChoice,
    resultChoices: choices,
    selectedRow,
    historyRows: read.rows,
    result:
      chosenSavedVersion !== undefined
        ? (selectedRow?.result ?? null)
        : task.state === "done"
          ? applyCurrentVerifiedPatch(task.result)
          : task.result,
    versionPage,
    resultsPage,
    onVersionChange: (version: number) => {
      setFollowLatest(false);
      void onChoose(version);
    },
    onSelectChoice: (key: string) => {
      setFollowLatest(false);
      if (key === "current") {
        void onChoose("current");
        return;
      }
      if (key.startsWith("saved:")) {
        const num = Number(key.slice("saved:".length));
        if (Number.isInteger(num) && num > 0) void onChoose(num);
      }
    },
    selectLatest: () => {
      setFollowLatest(true);
      if (task.state === "done") {
        setChosen(undefined);
      } else if (task.result_version > 0) {
        void onChoose(task.result_version);
      }
    },
    pinVersion: (version: number) => {
      if (!Number.isInteger(version) || version <= 0) return;
      setFollowLatest(false);
      setFailure(undefined);
      setChosen(version);
      if (task.state !== "done" || version !== newest) {
        void onChoose(version);
      }
    },
    applyVerifiedItem,
  };
}

/** The server takes a reason of one line. */
export function oneLine(reason: string) {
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
      const result = await networkResult(() =>
        cancelTaskAction({
          namespace,
          space,
          task,
          reason,
          ...(confirm && { confirm }),
          idempotencyKey: key,
        }),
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

export function useTaskFiling(
  source: TaskSource,
  allowed: boolean,
  onAnswer: (updated?: TaskDetail) => void,
) {
  const t = useTranslations();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string>();
  const busy = useRef(false);
  const attempt = useRef<{ goal: string; key: string } | undefined>(undefined);

  async function onSelect(goal: string) {
    if (!allowed || busy.current) return;
    busy.current = true;
    setPending(true);
    setError(undefined);
    if (attempt.current?.goal !== goal)
      attempt.current = { goal, key: newIdempotencyKey() };
    const { key } = attempt.current;
    const { namespace, space, task } = source;
    try {
      const result = await networkResult(() =>
        fileTaskAction({
          namespace,
          space,
          task,
          goal,
          idempotencyKey: key,
        }),
      );
      if (result.ok) {
        attempt.current = undefined;
        setError(undefined);
        onAnswer(result.value);
        return;
      }
      const message = result.messageKey
        ? t(result.messageKey)
        : (result.detail ?? t("web.tasks.goalPicker.saveFailed"));
      if (result.code === "unavailable") {
        setError(message);
        return;
      }
      attempt.current = undefined;
      setError(result.detail ?? message);
      onAnswer();
    } catch (caught) {
      setError(t("web.tasks.goalPicker.saveFailed"));
      throw caught;
    } finally {
      busy.current = false;
      setPending(false);
    }
  }

  return {
    pending,
    error,
    onSelect: (goal: string) => {
      void onSelect(goal);
    },
  };
}

const requestUnavailable =
  "Lorebay couldn’t get the result of this change. Try again.";

type HoldDeadline = {
  key: string;
  due: number;
};

type DecisionEntry = {
  answer: AnswerRecord | null;
  syncedKey?: string;
  local?: boolean;
  hold?: HoldDeadline;
};

function formatClockTime(iso: string, timeZone: string): string | undefined {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return undefined;
  return new Intl.DateTimeFormat("en-US", {
    hour: "numeric",
    minute: "2-digit",
    timeZone,
  }).format(date);
}

function formatBeatenBy(
  beatenBy: {
    by: { id?: string; name: string };
    channel: string;
    at: string;
  },
  timeZone: string,
  reader?: string,
) {
  const at = formatClockTime(beatenBy.at, timeZone);
  const rawChannel = beatenBy.channel.trim();
  const channel =
    rawChannel.toLowerCase() === "on the web" ? "on the web" : rawChannel;
  const who =
    reader && beatenBy.by.id && beatenBy.by.id === reader
      ? "you"
      : beatenBy.by.name;
  return `${[`Already answered by ${who}`, channel, at ? `at ${at}` : ""]
    .filter(Boolean)
    .join(" ")}.`;
}

function entriesFromInitialHolds(
  initialHolds: readonly InitialHold[],
  now: number,
): Record<string, DecisionEntry> {
  const entries: Record<string, DecisionEntry> = {};
  for (const { answer, holdKey, remainingMs } of initialHolds) {
    const due = now + remainingMs;
    entries[answer.id] = {
      answer: { ...answer, due },
      syncedKey: holdKey,
      hold: { key: `${holdKey}:${String(due)}`, due },
    };
  }
  return entries;
}

export function useTaskDecision(
  source: Pick<TaskSource, "namespace" | "space">,
  allowed: boolean,
  activeRequestId: string | undefined,
  initialHolds: readonly InitialHold[],
  onDone: () => void,
  timeZone = "UTC",
  reader?: string,
) {
  const [entries, setEntries] = useState<Record<string, DecisionEntry>>(() =>
    entriesFromInitialHolds(initialHolds, Date.now()),
  );
  const pending = useRef(false);
  const undoneKeys = useRef(new Set<string>());

  const refreshAtDeadline = useEffectEvent(() => {
    onDone();
  });

  const syncServerHolds = useEffectEvent(() => {
    const now = Date.now();
    const serverById = new Map(
      initialHolds.map((item) => [item.answer.id, item]),
    );
    setEntries((current) => {
      let changed = false;
      const next: Record<string, DecisionEntry> = {};

      for (const [id, entry] of Object.entries(current)) {
        const server = serverById.get(id);
        if (server && !undoneKeys.current.has(server.holdKey)) {
          if (
            entry.syncedKey === server.holdKey ||
            (entry.local &&
              entry.hold &&
              entry.answer?.optionId === server.answer.optionId)
          ) {
            // Preserve the browser-anchored deadline across refreshes and pager hops.
            next[id] =
              entry.syncedKey === server.holdKey
                ? entry
                : { ...entry, syncedKey: server.holdKey, local: false };
            if (next[id] !== entry) changed = true;
          } else {
            const due = now + server.remainingMs;
            next[id] = {
              answer: { ...server.answer, due },
              syncedKey: server.holdKey,
              hold: { key: `${server.holdKey}:${String(due)}`, due },
            };
            changed = true;
          }
        } else if (entry.local) {
          next[id] = entry;
        } else {
          changed = true;
        }
      }

      for (const server of initialHolds) {
        if (
          !(server.answer.id in next) &&
          !undoneKeys.current.has(server.holdKey)
        ) {
          const due = now + server.remainingMs;
          next[server.answer.id] = {
            answer: { ...server.answer, due },
            syncedKey: server.holdKey,
            hold: { key: `${server.holdKey}:${String(due)}`, due },
          };
          changed = true;
        }
      }

      return changed ? next : current;
    });
  });

  const initialHoldsKey = initialHolds
    .map(({ holdKey }) => holdKey)
    .join("\u0000");

  useEffect(() => {
    syncServerHolds();
  }, [initialHoldsKey]);

  useEffect(() => {
    const timers: ReturnType<typeof setTimeout>[] = [];
    const now = Date.now();
    const serverById = new Map(
      initialHolds.map((item) => [item.answer.id, item]),
    );
    for (const [id, entry] of Object.entries(entries)) {
      if (entry.hold) {
        const { key, due } = entry.hold;
        timers.push(
          setTimeout(
            () => {
              setEntries((current) => {
                const latest = current[id];
                if (!latest || latest.hold?.key !== key || !latest.answer)
                  return current;
                return {
                  ...current,
                  [id]: {
                    ...latest,
                    answer: { ...latest.answer, due: undefined },
                    hold: undefined,
                  },
                };
              });
              refreshAtDeadline();
            },
            Math.max(0, due - now),
          ),
        );
      } else if (entry.syncedKey && entry.answer && !entry.answer.due) {
        const server = serverById.get(id);
        if (server && server.holdKey === entry.syncedKey) {
          timers.push(
            setTimeout(
              () => {
                refreshAtDeadline();
              },
              Math.max(100, server.remainingMs + 100),
            ),
          );
        }
      }
    }
    return () => {
      for (const timer of timers) clearTimeout(timer);
    };
  }, [entries, initialHolds]);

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
      const result = await networkResult(() =>
        answerTaskRequestAction({
          namespace: source.namespace,
          space: source.space,
          request: ask.id,
          version,
          ...(optionId !== undefined ? { option: optionId } : { text: words }),
          idempotencyKey: newIdempotencyKey(),
        }),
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
          error: formatBeatenBy(hold.beaten_by, timeZone, reader),
        };
      }
      const isHeld = Boolean(
        hold && hold.kind === "pick" && hold.state === "held",
      );
      if (!isHeld && result.value.outcome !== "done") {
        setEntries((current) =>
          ask.id in current
            ? Object.fromEntries(
                Object.entries(current).filter(([key]) => key !== ask.id),
              )
            : current,
        );
        onDone();
        return {
          ok: false,
          code: `request.${result.value.outcome}`,
          outcomeKind: "pending",
          error:
            result.value.detail ??
            (result.value.outcome === "partly_done"
              ? "Partly recorded; this request is still waiting."
              : "Recorded; this request is still waiting."),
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
      setEntries((current) => ({
        ...current,
        [ask.id]: {
          answer: nextAnswer,
          local: true,
          hold:
            due !== undefined
              ? {
                  key: `${ask.id}:${String(version)}:${optionId ?? ""}:${String(due)}`,
                  due,
                }
              : undefined,
        },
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
      const result = await networkResult(() =>
        answerTaskRequestAction({
          namespace: source.namespace,
          space: source.space,
          request: ask.id,
          version,
          undo: true,
          idempotencyKey: newIdempotencyKey(),
        }),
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
      const hold = result.value.hold;
      if (hold && hold.kind === "pick" && hold.state === "beaten") {
        onDone();
        return {
          ok: false,
          code: "request.already_decided",
          error: formatBeatenBy(hold.beaten_by, timeZone, reader),
        };
      }
      const clearedKey = entries[ask.id]?.syncedKey;
      if (clearedKey) undoneKeys.current.add(clearedKey);
      setEntries((current) =>
        ask.id in current
          ? Object.fromEntries(
              Object.entries(current).filter(([key]) => key !== ask.id),
            )
          : current,
      );
      onDone();
      if (result.value.outcome === "partly_done") {
        return {
          ok: false,
          code: "request.partly_done",
          outcomeKind: "pending",
          error:
            result.value.detail ??
            "Your pick was undone, though the request is still partly decided.",
        };
      }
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
      const result = await networkResult(() =>
        decideTaskApprovalAction({
          namespace: source.namespace,
          space: source.space,
          request: ask.id,
          operation: decision.operation,
          version: decision.version,
          reason: "reason" in decision ? decision.reason : undefined,
          idempotencyKey: newIdempotencyKey(),
        }),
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
      if (result.value.outcome !== "done") {
        onDone();
        return {
          ok: false,
          code: `request.${result.value.outcome}`,
          outcomeKind: "pending",
          error:
            result.value.detail ??
            (result.value.outcome === "partly_done"
              ? "Recorded; more approvals are still needed."
              : "Recorded; this task is still waiting."),
        };
      }
      const nextAnswer: AnswerRecord = {
        id: ask.id,
        taskId: ask.taskId,
        spaceId: ask.spaceId,
        requestVersion: decision.version,
        words:
          decision.operation === "approve_request" ? "Approved" : "Declined",
        reason:
          decision.operation === "decline_request"
            ? decision.reason?.trim() || undefined
            : undefined,
        date: "just now",
        channel: "on the web",
      };
      setEntries((current) => ({
        ...current,
        [ask.id]: {
          answer: nextAnswer,
          local: true,
        },
      }));
      onDone();
      return { ok: true };
    } catch {
      return { ok: false, error: requestUnavailable };
    } finally {
      pending.current = false;
    }
  }

  const answerRecord = activeRequestId
    ? (entries[activeRequestId]?.answer ?? null)
    : null;

  return {
    answerRecord,
    onAnswer: (ask: Ask, input: TaskAnswer, channel: string) =>
      answer(ask, input, channel),
    onUndoAnswer: (ask: Ask, record: AnswerRecord) => undo(ask, record),
    onApproval: (ask: Ask, decision: TaskApproval) => approve(ask, decision),
  };
}
