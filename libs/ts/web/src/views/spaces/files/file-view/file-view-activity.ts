"use client";

import { useTranslations } from "#translator";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  createContext,
  useCallback,
  useRef,
  useState,
  type ReactNode,
} from "react";

export const FileViewActivity = createContext(true);

export type FileActionResult =
  | undefined
  | {
      kind: "refused" | "pending" | "unknown" | "failed";
      message?: string;
      blocked?: boolean;
      check?: FileSubmission;
      limit?: { figure: string; setBy: string; end?: ReactNode };
    };

type FileSubmission = () => FileActionResult | Promise<FileActionResult>;

type CommentReceipt = {
  promise: Promise<undefined>;
  outcome?: WriteOutcome;
};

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

type ReportReceipt = { target: boolean; afterRead?: number } & (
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
  const t = useTranslations();
  const operationClaims = useRef(new Map<string, OperationReceipt>());
  const commentReceipts = useRef(new Map<string, CommentReceipt>());
  const [commentOutcomes, setCommentOutcomes] = useState<
    ReadonlyMap<string, ReadonlyMap<string | undefined, WriteOutcome>>
  >(new Map());
  const reportProjections = useRef(new Map<string, boolean>());
  const reportReads = useRef(new Map<string, number>());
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
    (key: string, value: boolean, readVersion?: number) => {
      reportProjections.current.set(key, value);
      if (readVersion !== undefined) reportReads.current.set(key, readVersion);
      const receipt = reportClaims.current.get(key);
      if (!receipt) return;
      if (receipt.phase === "complete" && receipt.target === value)
        recordReport(key, undefined);
      else if (
        receipt.phase === "answered" &&
        receipt.outcome.kind === "unknown" &&
        receipt.afterRead !== undefined &&
        readVersion !== undefined &&
        readVersion > receipt.afterRead
      )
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
        recordOperation(key, { outcome: { kind: "unknown" } });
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
            outcome = { kind: "unknown" };
          }
          if (outcome)
            recordReport(key, {
              target,
              phase: "answered",
              outcome,
              afterRead: reportReads.current.get(key),
            });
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
    replyToId?: string,
  ): Promise<undefined> {
    function settle(outcome?: WriteOutcome) {
      setCommentOutcomes((current) => {
        const outcomes = new Map(current.get(thread));
        if (outcome) outcomes.set(replyToId, outcome);
        else outcomes.delete(replyToId);
        const next = new Map(current);
        if (outcomes.size) next.set(thread, outcomes);
        else next.delete(thread);
        return next;
      });
    }
    const existing = commentReceipts.current.get(key);
    if (existing) {
      settle(existing.outcome);
      return existing.promise;
    }
    settle();
    const receipt: CommentReceipt = {
      promise: Promise.resolve().then(async () => {
        let result: FileActionResult;
        try {
          result = await send();
        } catch {
          result = { kind: "unknown" };
        }
        if (!result || result.kind === "refused")
          commentReceipts.current.delete(key);
        if (!result) {
          settle();
          return undefined;
        }
        receipt.outcome =
          result.kind === "pending"
            ? {
                kind: "pending",
                message:
                  result.message ||
                  t("web.files.fileViewActivity.commentPending"),
              }
            : result;
        settle(receipt.outcome);
        throw new Error("Only a confirmed post can clear the comment draft.");
      }),
    };
    commentReceipts.current.set(key, receipt);
    return receipt.promise;
  }

  return {
    operation,
    admitRepeatOffer,
    observeReport,
    reportOperation,
    sendComment,
    commentOutcomes,
    retiredOffers,
    retireOffer,
  };
}

export const FileOperations = createContext<
  ReturnType<typeof useFileOperations> | undefined
>(undefined);
