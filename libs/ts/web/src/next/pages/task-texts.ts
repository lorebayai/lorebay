"use client";

import { useTranslations } from "#translator";
import type { TaskResult } from "../../api/tasks";
import type { TaskFilesRead } from "../handlers/task-results";
import { readingFiles } from "./task-reading";
import type { TaskSource } from "./task-session";
import { useFreshRead } from "./use-fresh-read";

export function taskFileContentUrl(
  { webBase, namespace, space }: TaskSource,
  file: string,
  version: number,
): URL {
  const url = new URL(`${webBase.replace(/\/+$/u, "")}/web/file-content`);
  url.search = new URLSearchParams({
    namespace,
    space,
    file,
    v: String(version),
  }).toString();
  return url;
}

export type FailedResultFile = {
  id: string;
  key: string;
  name: string;
  version: number;
  status?: number;
};

export function useTaskFiles(
  source: TaskSource,
  version: number | undefined,
  revision: unknown,
) {
  const t = useTranslations();
  const { webBase, ...scope } = source;
  const url = new URL(`${webBase.replace(/\/+$/u, "")}/web/task-results`);
  url.search = new URLSearchParams({
    ...scope,
    view: "files",
    ...(version !== undefined && { version: String(version) }),
  }).toString();
  return useFreshRead(url.href, revision, async (signal) => {
    const response = await fetch(url, { signal, cache: "no-store" });
    if (!response.ok) throw new Error(t("web.tasks.taskPage.readFilesFailed"));
    const {
      files,
      result,
      hidden_runs: hiddenRunsRecord,
      hidden_runs_unavailable: hiddenRunsUnavailable,
      previews_released: previewsReleased,
      tile_previews: tilePreviews,
    } = (await response.json()) as TaskFilesRead;
    const texts = new Map<string, string>();
    const refused = new Map<string, number>();
    const failedFiles: FailedResultFile[] = [];
    const hiddenRuns = new Map<string, number>();
    for (const [key, count] of Object.entries(hiddenRunsRecord)) {
      if (typeof count === "number" && Number.isFinite(count) && count >= 0) {
        hiddenRuns.set(key, count);
      }
    }
    const unavailableHidden = new Set(hiddenRunsUnavailable);
    if (!result || version === undefined)
      return {
        files,
        result,
        texts,
        failedFiles,
        hiddenRuns,
        unavailableHidden,
        previewsReleased,
        tilePreviews,
      };

    const deliverableNames = new Map(
      result.deliverables.flatMap((item) =>
        "id" in item ? [[item.id, { key: item.key, name: item.name }]] : [],
      ),
    );
    await Promise.all(
      readingFiles(result).map(async ({ id, version: fileVersion }) => {
        const meta = deliverableNames.get(id);
        try {
          const file = await fetch(
            taskFileContentUrl(source, id, fileVersion),
            {
              signal,
              cache: "no-store",
            },
          );
          if (file.ok)
            texts.set(`${id}:${String(fileVersion)}`, await file.text());
          else if ([401, 403, 404, 409].includes(file.status))
            refused.set(id, file.status);
          else
            failedFiles.push({
              id,
              key: meta?.key ?? id,
              name: meta?.name ?? id,
              version: fileVersion,
              status: file.status,
            });
        } catch (error) {
          if (signal.aborted) throw error;
          failedFiles.push({
            id,
            key: meta?.key ?? id,
            name: meta?.name ?? id,
            version: fileVersion,
          });
        }
      }),
    );
    const refreshed = new Map<string, TaskResult["deliverables"][number]>();
    if (
      [...refused.values()].some((status) => status === 404 || status === 409)
    ) {
      const retry = await fetch(url, { signal, cache: "no-store" });
      if (retry.ok) {
        const latest = (await retry.json()) as TaskFilesRead;
        for (const item of latest.result?.deliverables ?? []) {
          if ("tombstone" in item) refreshed.set(item.key, item);
        }
      }
    }
    const deliverables = result.deliverables.flatMap(
      (item): TaskResult["deliverables"] => {
        if (!("id" in item)) return [item];
        const status = refused.get(item.id);
        if (status === undefined) return [item];
        const tombstone = refreshed.get(item.key);
        if (tombstone) return [tombstone];
        failedFiles.push({
          id: item.id,
          key: item.key,
          name: item.name,
          version: item.version ?? version,
          status,
        });
        return [item];
      },
    );
    const open = result.open.filter(
      ({ passage }) =>
        !passage ||
        !refused.has(passage.file.id) ||
        failedFiles.some((file) => file.id === passage.file.id),
    );
    return {
      files,
      result: { deliverables, open },
      texts,
      failedFiles,
      hiddenRuns,
      unavailableHidden,
      previewsReleased,
      tilePreviews,
    };
  });
}
