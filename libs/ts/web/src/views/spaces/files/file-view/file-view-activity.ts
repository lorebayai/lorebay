"use client";

import { createContext, useCallback, useRef, useState } from "react";
import { viewStateKey } from "../../../../shell/route-navigation";

export const FileViewActivity = createContext(true);

export type FileActionResult =
  | undefined
  | {
      kind: "refused" | "pending" | "unknown";
      message?: string;
    };

type FileSubmission = () => FileActionResult | Promise<FileActionResult>;

export function useFileOperations() {
  const claimed = useRef(new Set<string>());
  const commentReceipts = useRef(new Map<string, Promise<undefined>>());
  const [unresolvedComments, setUnresolvedComments] = useState<
    ReadonlyMap<string, "pending" | "unknown">
  >(new Map());
  const transports = useRef(new Set<string>());
  const [sending, setSending] = useState<ReadonlySet<string>>(new Set());
  const [reported, setReported] = useState<
    ReadonlyMap<string, { value: boolean; turn: number }>
  >(new Map());
  const observeReport = useCallback((key: string, value: boolean) => {
    setReported((previous) => {
      const report = previous.get(key);
      if (report?.value === value) return previous;
      return new Map(previous).set(key, {
        value,
        turn: report ? report.turn + 1 : 0,
      });
    });
  }, []);
  const [retiredOffers, setRetiredOffers] = useState<ReadonlySet<string>>(
    new Set(),
  );
  const retireOffer = useCallback((key: string) => {
    setRetiredOffers((previous) =>
      previous.has(key) ? previous : new Set(previous).add(key),
    );
  }, []);
  const [results, setResults] = useState<
    ReadonlyMap<string, NonNullable<FileActionResult>>
  >(new Map());

  function record(key: string, outcome: NonNullable<FileActionResult>) {
    setResults((current) => new Map(current).set(key, outcome));
  }

  function submit(key: string, send: FileSubmission, transport?: string) {
    if (
      claimed.current.has(key) ||
      (transport && transports.current.has(transport))
    )
      return;
    if (transport) {
      transports.current.add(transport);
      setSending(new Set(transports.current));
    }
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
      } finally {
        if (transport) {
          transports.current.delete(transport);
          setSending(new Set(transports.current));
        }
      }
    }
    void run();
  }

  function operation(key: string, transport?: string) {
    const outcome = results.get(key);
    return {
      outcome,
      pending:
        (!!outcome && outcome.kind !== "refused") ||
        (transport !== undefined && sending.has(transport)),
      submit: (send: FileSubmission) => {
        submit(key, send, transport);
      },
    };
  }

  function reportOperation(key: string, value: boolean) {
    const last = reported.get(key);
    const turn = last ? last.turn + Number(last.value !== value) : 0;
    return operation(viewStateKey(key, turn), viewStateKey(key, !value));
  }

  function sendComment(
    thread: string,
    key: string,
    send: FileSubmission,
  ): Promise<undefined> {
    const existing = commentReceipts.current.get(key);
    if (existing) return existing;
    function unresolved(kind: "pending" | "unknown"): never {
      setUnresolvedComments((current) => new Map(current).set(thread, kind));
      throw new Error(
        kind === "pending"
          ? "The comment is still pending."
          : "The comment’s outcome is unknown.",
      );
    }
    const receipt = Promise.resolve().then(async () => {
      let result: FileActionResult;
      try {
        result = await send();
      } catch {
        return unresolved("unknown");
      }
      if (!result || result.kind === "refused") {
        commentReceipts.current.delete(key);
        if (result)
          throw new Error(result.message ?? "The comment was refused.");
        return undefined;
      }
      return unresolved(result.kind);
    });
    commentReceipts.current.set(key, receipt);
    return receipt;
  }

  return {
    operation,
    observeReport,
    reportOperation,
    sendComment,
    unresolvedComments,
    retiredOffers,
    retireOffer,
  };
}

export const FileOperations = createContext<
  ReturnType<typeof useFileOperations> | undefined
>(undefined);
