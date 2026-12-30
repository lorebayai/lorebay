"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import {
  isRetryableUploadStatus,
  UPLOAD_PART_BYTES,
  uploadProgressSchema,
} from "../../api/files";
import {
  draftSignedOutKey,
  newIdempotencyKey,
  SessionEndedError,
} from "../../shell/action-result";
import { useWebSettings } from "../../shell/web-settings";
import type { TaskUploadRowData } from "../../views/spaces/tasks/task-page/add-file";
import {
  reportTaskUploadAction,
  startTaskUploadAction,
  type TaskUploadActionResult,
} from "../actions/task";
import type { TaskFilesRead } from "../handlers/task-results";

// `Retry-After` counts whole seconds, so no server asks for a shorter wait.
const REPORT_RETRY_DELAY_MS = 1_000;

type TaskUploadStore = NonNullable<TaskUploadRowData["store"]>;
type TaskUploadFailure = Extract<
  TaskUploadActionResult<unknown>,
  { ok: false }
>;

function retryDelayMs(retryAfter = "") {
  const ms = /^\d+$/u.test(retryAfter)
    ? Number(retryAfter) * 1_000
    : Date.parse(retryAfter) - Date.now();
  return Number.isNaN(ms)
    ? REPORT_RETRY_DELAY_MS
    : Math.max(REPORT_RETRY_DELAY_MS, ms);
}

/** Whether a failed report leaves it open that the server added the file. */
function leavesReportUnknown({ status, code }: TaskUploadFailure) {
  return (
    code === "server.unreachable" ||
    code === "server.invalid_answer" ||
    status === 408 ||
    (status >= 500 && status !== 501)
  );
}

interface UploadMeta {
  accountId: string;
  target: { namespaceId: string; spaceId: string; taskId: string };
  startKey: string;
  reportKey: string;
  file?: File;
}

async function readPartProblem(
  response: Response,
): Promise<{ code?: string; detail?: string }> {
  try {
    const raw: unknown = await response.json();
    if (typeof raw !== "object" || raw === null) return {};
    const record = raw as Record<string, unknown>;
    return {
      code: typeof record.code === "string" ? record.code : undefined,
      detail: typeof record.detail === "string" ? record.detail : undefined,
    };
  } catch {
    return {};
  }
}

// A renamed file's row stays until dismissed, because the file list doesn't say it was renamed.
export function listedUpload(
  row: TaskUploadRowData,
  fileIds: ReadonlySet<string>,
): boolean {
  return (
    row.phase === "sent" &&
    row.assignedName === row.name &&
    row.fileId !== undefined &&
    fileIds.has(row.fileId)
  );
}

export function useTaskUploads({
  webBase,
  namespaceId,
  spaceId,
  taskId,
  accountId,
  canAdd,
  onRefresh,
}: {
  webBase: string;
  namespaceId: string;
  spaceId: string;
  taskId: string;
  accountId?: string;
  canAdd: boolean;
  onRefresh: () => void;
}) {
  const rowsRef = useRef<TaskUploadRowData[]>([]);
  const metaRef = useRef(new Map<string, UploadMeta>());
  const [rows, setRows] = useState<readonly TaskUploadRowData[]>([]);
  const runningRef = useRef(false);
  const canAddRef = useRef(canAdd);
  const accountIdRef = useRef(accountId);
  const onRefreshRef = useRef(onRefresh);
  const webBaseRef = useRef(webBase);
  const leftRef = useRef(false);
  const reportRetryMs = useWebSettings().forms.uploadReportRetryMs;

  useEffect(() => {
    leftRef.current = false;
    return () => {
      leftRef.current = true;
    };
  }, []);

  useEffect(() => {
    canAddRef.current = canAdd;
    accountIdRef.current = accountId;
    onRefreshRef.current = onRefresh;
    webBaseRef.current = webBase;
  }, [canAdd, accountId, onRefresh, webBase]);

  function commit(next: TaskUploadRowData[]) {
    rowsRef.current = next;
    setRows(next);
  }

  function patch(key: string, update: Partial<TaskUploadRowData>) {
    commit(
      rowsRef.current.map((row) =>
        row.key === key ? { ...row, ...update } : row,
      ),
    );
  }

  function refuseForViewer(code?: string, detail?: string) {
    commit(
      rowsRef.current.map((row) =>
        row.phase === "queued" || row.phase === "sending"
          ? {
              ...row,
              phase: "refused",
              status: undefined,
              code: code ?? "viewer.changed",
              detail,
              messageKey: "web.tasks.taskPage.viewerChanged",
            }
          : row,
      ),
    );
  }

  function applyFailure(key: string, failure: TaskUploadFailure) {
    if (failure.code === "viewer.changed") {
      refuseForViewer(failure.code, failure.detail);
      return;
    }
    if (failure.status === 401) onRefreshRef.current();
    patch(key, {
      phase: failure.kind,
      status: failure.status,
      code: failure.code,
      detail: failure.detail,
      messageKey: failure.messageKey,
    });
  }

  function finish(key: string, fileId: string, name: string, size: number) {
    const meta = metaRef.current.get(key);
    if (meta) meta.file = undefined;
    patch(key, {
      phase: "sent",
      fileId,
      assignedName: name,
      received: size,
      status: undefined,
      code: undefined,
      detail: undefined,
      messageKey: undefined,
    });
    onRefreshRef.current();
  }

  async function settleFromTaskFiles(
    key: string,
    size: number,
    store: TaskUploadStore,
    meta: UploadMeta,
  ) {
    const query = new URLSearchParams({
      namespace: meta.target.namespaceId,
      space: meta.target.spaceId,
      task: meta.target.taskId,
      view: "files",
    });
    const url = `${webBaseRef.current.replace(/\/+$/u, "")}/web/task-results?${query.toString()}`;
    try {
      const response = await fetch(url, { cache: "no-store" });
      if (response.ok) {
        const { files } = (await response.json()) as TaskFilesRead;
        const added = files.find((file) => file.id === store.fileId);
        if (added && "file_name" in added) {
          finish(key, added.id, added.file_name, size);
          return;
        }
      }
    } catch {
      // An unread list leaves the outcome unknown.
    }
    patch(key, { phase: "failed", code: "report.unknown" });
  }

  // The same idempotency key makes every repeat settle the same report.
  async function reportUntilSettled(
    { key, size }: TaskUploadRowData,
    store: TaskUploadStore,
    meta: UploadMeta,
  ) {
    let deadline: number | undefined;
    for (;;) {
      if (accountIdRef.current !== meta.accountId) {
        refuseForViewer();
        return;
      }
      let reported: Awaited<ReturnType<typeof reportTaskUploadAction>>;
      try {
        reported = await reportTaskUploadAction({
          accountId: meta.accountId,
          namespace: store.namespaceId,
          space: store.spaceId,
          file: store.fileId,
          store: store.storeId,
          sent: size,
          idempotencyKey: meta.reportKey,
        });
      } catch (error) {
        if (error instanceof SessionEndedError) {
          patch(key, {
            phase: "refused",
            status: 401,
            messageKey: draftSignedOutKey,
          });
          return;
        }
        break;
      }
      if (reported.ok) {
        finish(key, reported.value.id, reported.value.name, size);
        return;
      }
      if (
        reported.status !== 503 ||
        reported.code !== "idempotency.in_progress"
      ) {
        if (leavesReportUnknown(reported)) break;
        applyFailure(key, reported);
        return;
      }
      deadline ??= Date.now() + reportRetryMs;
      const delay = retryDelayMs(reported.retryAfter);
      if (Date.now() + delay >= deadline) break;
      await new Promise((resolve) => setTimeout(resolve, delay));
      // The server adds a clean file on its own; only this page's row needs the answer.
      if (leftRef.current) return;
    }
    await settleFromTaskFiles(key, size, store, meta);
  }

  async function processRow(initial: TaskUploadRowData): Promise<void> {
    const meta = metaRef.current.get(initial.key);
    if (!meta) return;
    if (accountIdRef.current !== meta.accountId) {
      refuseForViewer();
      return;
    }

    let row = initial;
    patch(row.key, {
      phase: "sending",
      status: undefined,
      code: undefined,
      detail: undefined,
      messageKey: undefined,
    });

    if (!row.store) {
      let started: Awaited<ReturnType<typeof startTaskUploadAction>>;
      try {
        started = await startTaskUploadAction({
          accountId: meta.accountId,
          namespace: meta.target.namespaceId,
          space: meta.target.spaceId,
          task: meta.target.taskId,
          name: row.name,
          size: row.size,
          idempotencyKey: meta.startKey,
        });
      } catch {
        patch(row.key, { phase: "failed", code: "network" });
        return;
      }
      if (!started.ok) {
        applyFailure(row.key, started);
        return;
      }
      if (!("file" in started.value)) {
        finish(row.key, started.value.id, started.value.name, row.size);
        return;
      }
      const store = {
        namespaceId: started.value.namespace_id,
        spaceId: started.value.space_id,
        fileId: started.value.file.id,
        storeId: started.value.id,
      };
      row = {
        ...row,
        store,
        fileId: store.fileId,
        received: started.value.received,
      };
      patch(row.key, {
        store,
        fileId: store.fileId,
        received: row.received,
      });
    }

    const store = row.store;
    if (!store) return;

    while (row.received < row.size) {
      if (accountIdRef.current !== meta.accountId) {
        refuseForViewer();
        return;
      }
      const file = meta.file;
      if (!file) {
        patch(row.key, { phase: "failed", code: "missing_file" });
        return;
      }
      const offset = row.received;
      const query = new URLSearchParams({
        namespace: store.namespaceId,
        space: store.spaceId,
        file: store.fileId,
        store: store.storeId,
        offset: String(offset),
      });
      const url = `${webBaseRef.current.replace(/\/+$/u, "")}/web/uploads/file?${query.toString()}`;
      let response: Response;
      try {
        response = await fetch(url, {
          method: "POST",
          headers: {
            "X-Lorebay-Request": "1",
            "X-Lorebay-Account": meta.accountId,
            "Content-Type": "application/octet-stream",
          },
          body: file.slice(offset, offset + UPLOAD_PART_BYTES),
          cache: "no-store",
        });
      } catch {
        patch(row.key, { phase: "failed", code: "network" });
        return;
      }
      if (!response.ok) {
        const problem = await readPartProblem(response);
        applyFailure(row.key, {
          ok: false,
          kind:
            response.status === 401 ||
            isRetryableUploadStatus(response.status, problem.code)
              ? "failed"
              : "refused",
          status: response.status,
          code: problem.code ?? `http_${String(response.status)}`,
          detail: problem.detail,
        });
        return;
      }
      let body: unknown;
      try {
        body = await response.json();
      } catch {
        patch(row.key, { phase: "failed", code: "server.invalid_answer" });
        return;
      }
      const parsed = uploadProgressSchema.safeParse(body);
      if (
        !parsed.success ||
        parsed.data.namespace_id !== store.namespaceId ||
        parsed.data.space_id !== store.spaceId ||
        parsed.data.file_id !== store.fileId ||
        parsed.data.store_id !== store.storeId ||
        parsed.data.received <= offset
      ) {
        patch(row.key, { phase: "failed", code: "server.invalid_answer" });
        return;
      }
      row = { ...row, received: parsed.data.received };
      patch(row.key, { received: row.received });
    }

    await reportUntilSettled(row, store, meta);
  }

  async function drain() {
    if (runningRef.current) return;
    runningRef.current = true;
    try {
      for (;;) {
        const next = rowsRef.current.find((row) => row.phase === "queued");
        if (!next) break;
        await processRow(next);
      }
    } finally {
      runningRef.current = false;
    }
  }

  function add(files: readonly File[]) {
    const activeAccount = accountIdRef.current;
    if (!canAddRef.current || !activeAccount || !files.length) return;
    const added: TaskUploadRowData[] = files.map((file) => {
      const key = newIdempotencyKey();
      metaRef.current.set(key, {
        accountId: activeAccount,
        target: { namespaceId, spaceId, taskId },
        startKey: newIdempotencyKey(),
        reportKey: newIdempotencyKey(),
        file,
      });
      return {
        key,
        name: file.name,
        size: file.size,
        phase: "queued",
        received: 0,
      };
    });
    commit([...rowsRef.current, ...added]);
    void drain();
  }

  function retry(key: string) {
    if (!canAddRef.current) return;
    const current = rowsRef.current.find((row) => row.key === key);
    if (!current || current.phase !== "failed") return;
    patch(key, {
      phase: "queued",
      status: undefined,
      code: undefined,
      detail: undefined,
      messageKey: undefined,
    });
    void drain();
  }

  function dismiss(key: string) {
    metaRef.current.delete(key);
    commit(rowsRef.current.filter((row) => row.key !== key));
  }

  const retire = useCallback(
    (files: readonly { id: string; file_name?: string }[]) => {
      const names = new Map(files.map((file) => [file.id, file.file_name]));
      const ids = new Set(names.keys());
      const next = rowsRef.current.flatMap((row): TaskUploadRowData[] => {
        const name = names.get(row.fileId ?? "");
        // A file whose report stayed unanswered can appear later.
        const settled: TaskUploadRowData =
          row.code === "report.unknown" && name !== undefined
            ? { ...row, phase: "sent", assignedName: name, code: undefined }
            : row;
        if (listedUpload(settled, ids)) {
          metaRef.current.delete(row.key);
          return [];
        }
        return [settled];
      });
      if (
        next.length !== rowsRef.current.length ||
        next.some((row, index) => row !== rowsRef.current[index])
      ) {
        rowsRef.current = next;
        setRows(next);
      }
    },
    [],
  );

  return { rows, add, retry, dismiss, retire };
}
