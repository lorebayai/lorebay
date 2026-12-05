"use client";

import { createContext, useRef, useState } from "react";

export const FileViewActivity = createContext(true);

export type FileActionResult =
  | undefined
  | {
      kind: "refused" | "pending" | "unknown";
      message?: string;
    };

export function useFileOperations() {
  const claimed = useRef(new Set<string>());
  const [results, setResults] = useState<
    ReadonlyMap<string, NonNullable<FileActionResult>>
  >(new Map());

  function record(key: string, outcome: NonNullable<FileActionResult>) {
    setResults((current) => new Map(current).set(key, outcome));
  }

  function submit(
    key: string,
    send: () => FileActionResult | Promise<FileActionResult>,
  ) {
    if (claimed.current.has(key)) return;
    claimed.current.add(key);
    record(key, { kind: "pending" });
    async function run() {
      try {
        const outcome = await send();
        if (!outcome) return;
        if (outcome.kind === "refused") claimed.current.delete(key);
        record(key, outcome);
      } catch {
        record(key, {
          kind: "unknown",
          message: "The outcome of this change is unknown.",
        });
      }
    }
    void run();
  }

  function operation(key: string) {
    const outcome = results.get(key);
    return {
      outcome,
      pending: !!outcome && outcome.kind !== "refused",
      submit: (send: () => FileActionResult | Promise<FileActionResult>) => {
        submit(key, send);
      },
    };
  }

  return { operation };
}

export const FileOperations = createContext<
  ReturnType<typeof useFileOperations> | undefined
>(undefined);
