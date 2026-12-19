"use client";

import { useEffect, useState } from "react";

import type { ReadingFile } from "./task-reading";
import type { TaskSource } from "./task-session";

export function useResultTexts(
  source: TaskSource,
  files: readonly ReadingFile[],
) {
  const { webBase, namespace, space } = source;
  const keys = files.map(({ id, version }) => `${id}:${String(version)}`);
  const keyList = keys.join("\n");
  const scope = `${webBase}\n${namespace}\n${space}`;
  const [stored, setStored] = useState<{
    scope: string;
    values: Record<string, string | null>;
  }>({ scope, values: {} });

  useEffect(() => {
    const askedKeys = keyList ? keyList.split("\n") : [];
    if (askedKeys.length === 0) return;
    const wanted = new Set(askedKeys);
    const controller = new AbortController();
    const base = `${webBase.replace(/\/+$/u, "")}/web/file-content`;
    for (const key of askedKeys) {
      const [file, version] = key.split(":");
      if (file === undefined || version === undefined) continue;
      const url = new URL(base);
      url.search = new URLSearchParams({
        namespace,
        space,
        file,
        v: version,
      }).toString();
      void fetch(url, { signal: controller.signal })
        .then(async (response) => {
          if (!response.ok) throw new Error("Couldn’t read the file.");
          return response.text();
        })
        .then(
          (text) => {
            if (controller.signal.aborted || !wanted.has(key)) return;
            setStored((prior) => {
              const values = prior.scope === scope ? prior.values : {};
              return { scope, values: { ...values, [key]: text } };
            });
          },
          (error: unknown) => {
            if (
              controller.signal.aborted ||
              (error instanceof DOMException && error.name === "AbortError") ||
              !wanted.has(key)
            )
              return;
            setStored((prior) => {
              const values = prior.scope === scope ? prior.values : {};
              return { scope, values: { ...values, [key]: null } };
            });
          },
        );
    }
    return () => {
      controller.abort();
    };
  }, [keyList, namespace, scope, space, webBase]);

  const values = stored.scope === scope ? stored.values : {};
  const texts = new Map<string, string>();
  for (const key of keys) {
    const value = values[key];
    if (typeof value === "string") texts.set(key, value);
  }
  const pending = keys.some((key) => !(key in values));
  return { texts, pending };
}
