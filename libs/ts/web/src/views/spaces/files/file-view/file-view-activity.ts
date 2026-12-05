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

type OperationReceipt = {
  outcome?: FileActionResult;
  generation: number;
  offers?: ReadonlyMap<string, number | null>;
};

function isOperationLocked(receipt?: OperationReceipt) {
  const outcome = receipt?.outcome;
  return !!outcome && outcome.kind !== "refused";
}

function canSubmitOperation(receipt?: OperationReceipt, offerId?: string) {
  return (
    !isOperationLocked(receipt) &&
    (offerId === undefined ||
      receipt?.offers?.get(offerId) === (receipt?.generation ?? 0))
  );
}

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
  const operationClaims = useRef(new Map<string, OperationReceipt>());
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
  const [results, setResults] = useState<ReadonlyMap<string, OperationReceipt>>(
    new Map(),
  );

  const recordOperation = useCallback(
    (key: string, change: Partial<OperationReceipt>) => {
      const receipt = {
        generation: 0,
        ...operationClaims.current.get(key),
        ...change,
      };
      operationClaims.current.set(key, receipt);
      setResults((current) => new Map(current).set(key, receipt));
    },
    [],
  );

  const admitRepeatOffer = useCallback(
    (key: string, offerId: string) => {
      const current = operationClaims.current.get(key);
      if (current?.offers?.has(offerId)) return;
      const generation = isOperationLocked(current)
        ? null
        : (current?.generation ?? 0);
      recordOperation(key, {
        offers: new Map(current?.offers).set(offerId, generation),
      });
    },
    [recordOperation],
  );

  function submit(key: string, send: FileSubmission, offerId?: string) {
    const current = operationClaims.current.get(key);
    if (!canSubmitOperation(current, offerId)) return;
    recordOperation(key, { outcome: { kind: "pending" } });
    async function run() {
      try {
        const outcome = await send();
        if (outcome) recordOperation(key, { outcome });
        else if (offerId !== undefined)
          recordOperation(key, {
            outcome: undefined,
            generation: (current?.generation ?? 0) + 1,
          });
      } catch {
        recordOperation(key, {
          outcome: {
            kind: "unknown",
            message: "The outcome of this change is unknown.",
          },
        });
      }
    }
    void run();
  }

  function operation(key: string, offerId?: string) {
    const receipt = results.get(key);
    return {
      outcome: receipt?.outcome,
      pending: !canSubmitOperation(receipt, offerId),
      submit: (send: FileSubmission) => {
        submit(key, send, offerId);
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
    admitRepeatOffer,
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
