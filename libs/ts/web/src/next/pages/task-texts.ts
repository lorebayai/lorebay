"use client";

import type { ReadingFile } from "./task-reading";
import type { TaskSource } from "./task-session";
import { useFreshRead } from "./use-fresh-read";

export function useResultTexts(
  { webBase, namespace, space, task }: TaskSource,
  files: readonly ReadingFile[],
  revision: unknown,
) {
  const keys = files.map(({ id, version }) => `${id}:${String(version)}`);
  const key = keys.length
    ? JSON.stringify([webBase, namespace, space, task, keys])
    : undefined;
  const texts = useFreshRead(key, revision, async (signal) => {
    const read = await Promise.all(
      files.map(async ({ id, version }) => {
        const url = new URL(`${webBase.replace(/\/+$/u, "")}/web/file-content`);
        url.search = new URLSearchParams({
          namespace,
          space,
          file: id,
          v: String(version),
        }).toString();
        const text = await fetch(url, { cache: "no-store", signal })
          .then((response) => (response.ok ? response.text() : null))
          .catch(() => null);
        return [`${id}:${String(version)}`, text] as const;
      }),
    );
    return new Map(
      read.flatMap(([key, text]) =>
        text === null ? [] : [[key, text] as const],
      ),
    );
  });
  return {
    texts: texts ?? new Map<string, string>(),
    pending: key !== undefined && texts === undefined,
  };
}
