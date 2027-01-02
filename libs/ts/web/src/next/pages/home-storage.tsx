"use client";

import { storageParts, TrimOlderVersionsDialog } from "@lorebay/ui/storage";
import { useTranslations } from "next-intl";
import { useEffect, useEffectEvent, useRef, useState } from "react";

import type { FileTrimPlan, FileTrimRun } from "../../api/files";
import { newIdempotencyKey } from "../../shell/action-result";
import { useWebSettings } from "../../shell/web-settings";
import type { HomeSpaceStorage } from "../../views/home/home-page/secondary";
import {
  previewFileTrimAction,
  readFileTrimStatusAction,
  startFileTrimAction,
} from "../actions/file";
import type { HomeStorageRead } from "./home-data";

const gb = (bytes: number) => bytes / 1e9;

type Dialog = {
  space: string;
  preview?: FileTrimPlan;
  pending?: boolean;
  error?: "running" | "expired" | "unanswered";
  detail?: string;
};

type Progress = {
  run: FileTrimRun | null;
  storage?: HomeStorageRead["storage"];
};

function newer(run: FileTrimRun | null, baseline: FileTrimRun | null) {
  if (!run) return false;
  if (!baseline) return true;
  if (run.id !== baseline.id)
    return (
      run.started_at > baseline.started_at ||
      (run.started_at === baseline.started_at && run.id > baseline.id)
    );
  return (
    run.versions_deleted + run.versions_kept >
      baseline.versions_deleted + baseline.versions_kept ||
    (run.state !== "running" && baseline.state === "running")
  );
}

export function useHomeStorage(
  namespace: { id: string; personId?: string },
  rows: readonly HomeStorageRead[] | undefined,
  phone: boolean,
  refresh: () => void,
) {
  const t = useTranslations();
  const pollMs = useWebSettings().live.trimPollMs;
  const [progress, setProgress] = useState<Record<string, Progress>>({});
  const [dialog, setDialog] = useState<Dialog>();
  const request = useRef(0);
  const starting = useRef(false);
  const { id, personId: viewer } = namespace;
  const target = (space: string) => ({
    namespace: id,
    space,
    viewer: viewer ?? "",
  });
  const selected = (row: HomeStorageRead) => {
    const latest = progress[row.id];
    return latest && newer(latest.run, row.trim?.run ?? null)
      ? latest
      : undefined;
  };
  const running =
    rows
      ?.filter(
        (row) =>
          row.trim && (selected(row)?.run ?? row.trim.run)?.state === "running",
      )
      .map(({ id }) => id)
      .join(",") ?? "";

  const record = (space: string, next: Progress) => {
    setProgress((old) => {
      const previous = old[space];
      if (
        previous?.run &&
        !newer(next.run, previous.run) &&
        next.run?.id !== previous.run.id
      )
        return old;
      if (
        previous?.run?.state !== "running" &&
        next.run?.state === "running" &&
        previous?.run?.id === next.run.id
      )
        return old;
      return { ...old, [space]: next };
    });
  };
  const read = useEffectEvent(async (space: string, live: () => boolean) => {
    try {
      const answer = await readFileTrimStatusAction(target(space));
      if (!live()) return;
      if (answer.ok) {
        record(space, answer.value);
        if (answer.value.run?.state !== "running") refresh();
      } else if (
        answer.status === 403 ||
        answer.status === 404 ||
        answer.status === 409
      ) {
        refresh();
      }
    } catch {
      // A later poll can recover a dropped request.
    }
  });
  useEffect(() => {
    if (!running) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    const poll = async () => {
      await Promise.all(
        running.split(",").map((space) => read(space, () => live)),
      );
      if (live) timer = setTimeout(() => void poll(), pollMs);
    };
    timer = setTimeout(() => void poll(), pollMs);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [running, pollMs]);

  async function preview(space: string) {
    const current = ++request.current;
    setDialog({ space });
    try {
      const answer = await previewFileTrimAction({
        ...target(space),
        idempotencyKey: newIdempotencyKey(),
      });
      if (current !== request.current) return;
      if (answer.ok) {
        setDialog({ space, preview: answer.value });
      } else {
        refuse(space, answer);
      }
    } catch {
      if (current === request.current)
        setDialog({ space, error: "unanswered" });
    }
  }

  function refuse(space: string, answer: { code: string; detail?: string }) {
    const error =
      answer.code === "file.trim_running"
        ? "running"
        : answer.code === "file.trim_plan_expired"
          ? "expired"
          : "unanswered";
    setDialog({ space, error, detail: answer.detail });
    if (error === "running") refresh();
  }

  async function confirm(reason: string) {
    if (!dialog?.preview || !reason || starting.current) return;
    starting.current = true;
    const { space, preview } = dialog;
    setDialog({ ...dialog, pending: true });
    try {
      const answer = await startFileTrimAction({
        ...target(space),
        plan: preview.plan,
        reason,
        idempotencyKey: newIdempotencyKey(),
      });
      if (answer.ok) {
        record(space, { run: answer.value });
        setDialog(undefined);
        refresh();
      } else {
        refuse(space, answer);
      }
    } catch {
      setDialog({ space, error: "unanswered" });
      refresh();
    } finally {
      starting.current = false;
    }
  }

  const spaces: HomeSpaceStorage[] | undefined = rows?.map((row) => {
    const override = row.trim && selected(row);
    const storage = override?.storage ?? row.storage;
    const run = override?.run ?? row.trim?.run;
    const limit = storage.limits?.find(({ kind }) => kind === "storage");
    return {
      id: row.id,
      name: row.name,
      usage: {
        usedGb: gb(limit?.used ?? storage.total),
        limitGb: limit ? gb(limit.stop) : undefined,
      },
      parts: storageParts(t, {
        current: gb(storage.current),
        older: gb(storage.older),
        evidence: gb(storage.evidence),
        other: limit ? gb(Math.max(0, limit.used - storage.total)) : undefined,
      }),
      trim:
        row.trim && viewer
          ? {
              status: run
                ? {
                    state: run.state,
                    deleted: run.versions_deleted,
                    freedGb: gb(run.bytes_deleted),
                    kept: run.versions_kept,
                  }
                : undefined,
              onOpen: () => void preview(row.id),
            }
          : undefined,
    };
  });

  return {
    spaces,
    dialog: dialog && (
      <TrimOlderVersionsDialog
        key={dialog.space}
        phone={phone}
        preview={
          dialog.preview && { ...dialog.preview, gb: gb(dialog.preview.bytes) }
        }
        error={dialog.error}
        detail={dialog.detail}
        pending={dialog.pending}
        onClose={() => {
          request.current += 1;
          setDialog(undefined);
        }}
        onRetry={() => void preview(dialog.space)}
        onConfirm={(reason) => void confirm(reason)}
      />
    ),
  };
}
