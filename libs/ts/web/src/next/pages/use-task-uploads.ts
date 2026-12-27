"use client";

import { useEffect, useRef, useState } from "react";
import { UPLOAD_PART_BYTES, uploadProgressSchema } from "../../api/files";
import { newIdempotencyKey } from "../../shell/action-result";
import type { TaskUploadRowData } from "../../views/spaces/tasks/task-page/add-file";
import { reportTaskUploadAction, startTaskUploadAction } from "../actions/task";

interface UploadEntry extends TaskUploadRowData {
  accountId: string;
  file?: File;
  startKey: string;
  reportKey: string;
  partKey?: { offset: number; key: string };
}

function toRow(entry: UploadEntry): TaskUploadRowData {
  return {
    key: entry.key,
    name: entry.name,
    assignedName: entry.assignedName,
    size: entry.size,
    phase: entry.phase,
    received: entry.received,
    fileId: entry.fileId,
    code: entry.code,
    detail: entry.detail,
    messageKey: entry.messageKey,
    store: entry.store,
  };
}

function isRetryableStatus(status: number, code?: string): boolean {
  if (status === 501) return false;
  if (status === 408 || status === 429 || status >= 500) return true;
  return status === 409 && code === "idempotency.in_progress";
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

export function useTaskUploads({
  webBase,
  namespaceId,
  spaceId,
  taskId,
  accountId,
  canAdd,
  onScreen,
  onRefresh,
}: {
  webBase: string;
  namespaceId: string;
  spaceId: string;
  taskId: string;
  accountId?: string;
  canAdd: boolean;
  onScreen: boolean;
  onRefresh: () => void;
}) {
  const entriesRef = useRef<UploadEntry[]>([]);
  const [rows, setRows] = useState<readonly TaskUploadRowData[]>([]);
  const runningRef = useRef(false);
  const mountedRef = useRef(true);
  const canAddRef = useRef(canAdd);
  const onScreenRef = useRef(onScreen);
  const accountIdRef = useRef(accountId);
  const onRefreshRef = useRef(onRefresh);
  const webBaseRef = useRef(webBase);
  const targetRef = useRef({ namespaceId, spaceId, taskId });

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    canAddRef.current = canAdd;
    onScreenRef.current = onScreen;
    accountIdRef.current = accountId;
    onRefreshRef.current = onRefresh;
    webBaseRef.current = webBase;
    targetRef.current = { namespaceId, spaceId, taskId };
  }, [
    canAdd,
    onScreen,
    accountId,
    onRefresh,
    webBase,
    namespaceId,
    spaceId,
    taskId,
  ]);

  function commit(next: UploadEntry[]) {
    entriesRef.current = next;
    if (mountedRef.current) setRows(next.map(toRow));
  }

  function patch(key: string, update: Partial<UploadEntry>) {
    commit(
      entriesRef.current.map((entry) =>
        entry.key === key ? { ...entry, ...update } : entry,
      ),
    );
  }

  function refusePendingForViewer(code?: string, detail?: string) {
    commit(
      entriesRef.current.map((entry) =>
        entry.phase === "queued" || entry.phase === "sending"
          ? {
              ...entry,
              phase: "refused" as const,
              code: code ?? "viewer.changed",
              detail,
              messageKey: "web.tasks.taskPage.viewerChanged" as const,
            }
          : entry,
      ),
    );
  }

  function canContinue(entry: UploadEntry): boolean {
    return (
      mountedRef.current &&
      onScreenRef.current &&
      canAddRef.current &&
      accountIdRef.current === entry.accountId
    );
  }

  async function processEntry(initial: UploadEntry): Promise<void> {
    let entry = initial;
    if (!canContinue(entry)) {
      if (accountIdRef.current !== entry.accountId) {
        refusePendingForViewer();
      }
      return;
    }
    patch(entry.key, {
      phase: "sending",
      code: undefined,
      detail: undefined,
      messageKey: undefined,
    });

    if (!entry.store) {
      const target = targetRef.current;
      let started: Awaited<ReturnType<typeof startTaskUploadAction>>;
      try {
        started = await startTaskUploadAction({
          accountId: entry.accountId,
          namespace: target.namespaceId,
          space: target.spaceId,
          task: target.taskId,
          name: entry.name,
          size: entry.size,
          idempotencyKey: entry.startKey,
        });
      } catch {
        patch(entry.key, { phase: "failed", code: "network" });
        return;
      }
      if (!started.ok) {
        if (started.code === "viewer.changed") {
          patch(entry.key, {
            phase: "refused",
            code: started.code,
            detail: started.detail,
            messageKey: started.messageKey,
          });
          refusePendingForViewer(started.code, started.detail);
          return;
        }
        if (started.status === 401) onRefreshRef.current();
        patch(entry.key, {
          phase: started.kind,
          code: started.code,
          detail: started.detail,
          messageKey: started.messageKey,
        });
        return;
      }
      if (!("file" in started.value)) {
        patch(entry.key, {
          phase: "sent",
          fileId: started.value.id,
          assignedName: started.value.name,
          received: entry.size,
          file: undefined,
          partKey: undefined,
        });
        onRefreshRef.current();
        return;
      }
      const store = {
        namespaceId: started.value.namespace_id,
        spaceId: started.value.space_id,
        fileId: started.value.file.id,
        storeId: started.value.id,
      };
      entry = {
        ...entry,
        store,
        fileId: store.fileId,
        received: started.value.received,
      };
      patch(entry.key, {
        store,
        fileId: store.fileId,
        received: started.value.received,
      });
    }

    const store = entry.store;
    if (!store) return;

    while (entry.received < entry.size) {
      if (!canContinue(entry)) {
        if (accountIdRef.current !== entry.accountId) refusePendingForViewer();
        else patch(entry.key, { phase: "queued" });
        return;
      }
      const file = entry.file;
      if (!file) {
        patch(entry.key, { phase: "failed", code: "missing_file" });
        return;
      }
      const offset = entry.received;
      const partKey =
        entry.partKey?.offset === offset
          ? entry.partKey
          : { offset, key: newIdempotencyKey() };
      entry = { ...entry, partKey };
      patch(entry.key, { partKey });

      const query = new URLSearchParams({
        namespace: store.namespaceId,
        space: store.spaceId,
        file: store.fileId,
        store: store.storeId,
        offset: String(offset),
      });
      const url = `${webBaseRef.current.replace(/\/+$/u, "")}/web/uploads/file?${query.toString()}`;
      const slice = file.slice(offset, offset + UPLOAD_PART_BYTES);

      let response: Response;
      try {
        response = await fetch(url, {
          method: "POST",
          headers: {
            "X-Lorebay-Request": "1",
            "X-Lorebay-Account": entry.accountId,
            "Idempotency-Key": partKey.key,
            "Content-Type": "application/octet-stream",
          },
          body: slice,
          cache: "no-store",
        });
      } catch {
        patch(entry.key, { phase: "failed", code: "network" });
        return;
      }

      if (!response.ok) {
        const problem = await readPartProblem(response);
        if (problem.code === "viewer.changed") {
          patch(entry.key, {
            phase: "refused",
            code: problem.code,
            detail: problem.detail,
            messageKey: "web.tasks.taskPage.viewerChanged",
          });
          refusePendingForViewer(problem.code, problem.detail);
          return;
        }
        if (response.status === 401) {
          patch(entry.key, {
            phase: "failed",
            code: problem.code ?? "auth.unauthorized",
            detail: problem.detail,
          });
          onRefreshRef.current();
          return;
        }
        patch(entry.key, {
          phase: isRetryableStatus(response.status, problem.code)
            ? "failed"
            : "refused",
          code: problem.code ?? `http_${String(response.status)}`,
          detail: problem.detail,
        });
        return;
      }

      let body: unknown;
      try {
        body = await response.json();
      } catch {
        patch(entry.key, { phase: "failed", code: "server.invalid_answer" });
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
        patch(entry.key, { phase: "failed", code: "server.invalid_answer" });
        return;
      }
      entry = {
        ...entry,
        received: parsed.data.received,
        partKey: undefined,
      };
      patch(entry.key, {
        received: parsed.data.received,
        partKey: undefined,
      });
    }

    if (!canContinue(entry)) {
      if (accountIdRef.current !== entry.accountId) refusePendingForViewer();
      else patch(entry.key, { phase: "queued" });
      return;
    }

    let reported: Awaited<ReturnType<typeof reportTaskUploadAction>>;
    try {
      reported = await reportTaskUploadAction({
        accountId: entry.accountId,
        namespace: store.namespaceId,
        space: store.spaceId,
        file: store.fileId,
        store: store.storeId,
        sent: entry.size,
        idempotencyKey: entry.reportKey,
      });
    } catch {
      patch(entry.key, { phase: "failed", code: "network" });
      return;
    }
    if (!reported.ok) {
      if (reported.code === "viewer.changed") {
        patch(entry.key, {
          phase: "refused",
          code: reported.code,
          detail: reported.detail,
          messageKey: reported.messageKey,
        });
        refusePendingForViewer(reported.code, reported.detail);
        return;
      }
      if (reported.status === 401) onRefreshRef.current();
      patch(entry.key, {
        phase: reported.kind,
        code: reported.code,
        detail: reported.detail,
        messageKey: reported.messageKey,
      });
      return;
    }
    patch(entry.key, {
      phase: "sent",
      fileId: reported.value.id,
      assignedName: reported.value.name,
      received: entry.size,
      file: undefined,
      partKey: undefined,
    });
    onRefreshRef.current();
  }

  async function drain() {
    if (runningRef.current) return;
    runningRef.current = true;
    try {
      while (mountedRef.current) {
        const next = entriesRef.current.find(
          (entry) => entry.phase === "queued",
        );
        if (!next) break;
        if (!canContinue(next)) {
          if (accountIdRef.current !== next.accountId) {
            refusePendingForViewer();
          }
          break;
        }
        await processEntry(next);
      }
    } finally {
      runningRef.current = false;
    }
  }

  function add(files: readonly File[]) {
    const activeAccount = accountIdRef.current;
    if (!canAddRef.current || !onScreenRef.current || !activeAccount) return;
    if (!files.length) return;
    const added: UploadEntry[] = files.map((file) => ({
      key: newIdempotencyKey(),
      accountId: activeAccount,
      name: file.name,
      size: file.size,
      file,
      startKey: newIdempotencyKey(),
      reportKey: newIdempotencyKey(),
      phase: "queued",
      received: 0,
    }));
    commit([...entriesRef.current, ...added]);
    void drain();
  }

  function retry(key: string) {
    if (!canAddRef.current || !onScreenRef.current) return;
    const current = entriesRef.current.find((entry) => entry.key === key);
    if (!current || current.phase !== "failed") return;
    patch(key, {
      phase: "queued",
      code: undefined,
      detail: undefined,
      messageKey: undefined,
    });
    void drain();
  }

  function dismiss(key: string) {
    commit(entriesRef.current.filter((entry) => entry.key !== key));
  }

  return { rows, add, retry, dismiss };
}
