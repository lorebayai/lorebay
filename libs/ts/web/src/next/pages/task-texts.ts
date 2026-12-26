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
    const { files, result } = (await response.json()) as TaskFilesRead;
    const texts = new Map<string, string>();
    const refused = new Map<string, number>();
    if (!result || version === undefined) return { files, result, texts };

    await Promise.all(
      readingFiles(result).map(async ({ id, version }) => {
        const file = await fetch(taskFileContentUrl(source, id, version), {
          signal,
          cache: "no-store",
        });
        if (file.ok) texts.set(`${id}:${String(version)}`, await file.text());
        else if ([401, 403, 404, 409].includes(file.status))
          refused.set(id, file.status);
      }),
    );
    const deliverables = result.deliverables.flatMap(
      (item): TaskResult["deliverables"] => {
        if (!("id" in item)) return [item];
        const status = refused.get(item.id);
        if (status === undefined) return [item];
        return status === 409
          ? [
              {
                key: item.key,
                name: t("web.tasks.taskPage.deletedFileName"),
                role: item.role ?? "supporting",
                tombstone: t("web.tasks.taskPage.fileVersionDeleted"),
              },
            ]
          : [];
      },
    );
    const open = result.open.filter(
      ({ passage }) => !passage || !refused.has(passage.file.id),
    );
    return { files, result: { deliverables, open }, texts };
  });
}
