"use client";

import { createContext, useCallback, useRef, useState } from "react";

export const FileViewActivity = createContext(true);

export type FileActionResult =
  | undefined
  | {
      kind: "refused" | "pending" | "unknown";
      message?: string;
    };

type FileSubmission = () => FileActionResult | Promise<FileActionResult>;

type ReportReceipt = { target: boolean } & (
  | { phase: "sending" | "complete" }
  | { phase: "answered"; outcome: NonNullable<FileActionResult> }
);

function reportIsLocked(receipt?: ReportReceipt) {
  return (
    !!receipt &&
    (receipt.phase !== "answered" || receipt.outcome.kind !== "refused")
  );
}

export function useFileOperations() {
  const claimed = useRef(new Set<string>());
  const commentReceipts = useRef(new Map<string, Promise<undefined>>());
  const [unresolvedComments, setUnresolvedComments] = useState<
    ReadonlyMap<string, "pending" | "unknown">
  >(new Map());
  const reportProjections = useRef(new Map<string, boolean>());
  const reportClaims = useRef(new Map<string, ReportReceipt>());
  const [reportReceipts, setReportReceipts] = useState<
    ReadonlyMap<string, ReportReceipt>
  >(new Map());

  const recordReport = useCallback(
    (key: string, receipt: ReportReceipt | undefined) => {
      if (receipt) reportClaims.current.set(key, receipt);
      else reportClaims.current.delete(key);
      setReportReceipts(new Map(reportClaims.current));
    },
    [],
  );

  const observeReport = useCallback(
    (key: string, value: boolean) => {
      reportProjections.current.set(key, value);
      const receipt = reportClaims.current.get(key);
      if (receipt?.phase === "complete" && receipt.target === value)
        recordReport(key, undefined);
    },
    [recordReport],
  );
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

  function submit(key: string, send: FileSubmission) {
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
      submit: (send: FileSubmission) => {
        submit(key, send);
      },
    };
  }

  function reportOperation(key: string, current: boolean) {
    const receipt = reportReceipts.get(key);
    return {
      outcome: receipt?.phase === "answered" ? receipt.outcome : undefined,
      pending: reportIsLocked(receipt),
      submit(send: FileSubmission) {
        if (
          reportIsLocked(reportClaims.current.get(key)) ||
          reportProjections.current.get(key) !== current
        )
          return;
        const target = !current;
        recordReport(key, { target, phase: "sending" });
        async function run() {
          let outcome: FileActionResult;
          try {
            outcome = await send();
          } catch {
            outcome = {
              kind: "unknown",
              message: "The outcome of this report is unknown.",
            };
          }
          if (outcome)
            recordReport(key, { target, phase: "answered", outcome });
          else if (reportProjections.current.get(key) === target)
            recordReport(key, undefined);
          else recordReport(key, { target, phase: "complete" });
        }
        void run();
      },
    };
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
