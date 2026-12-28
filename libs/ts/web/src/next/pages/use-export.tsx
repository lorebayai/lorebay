"use client";

import { useLocale, useTranslations } from "#translator";
import { formats } from "@lorebay/ui/format";
import { useRouter } from "next/navigation";
import { useEffect, useRef, useState, type RefObject } from "react";

import type { ExportRecord } from "../../api/exports";
import {
  connectionMissingKey,
  noAnswerKey,
  newIdempotencyKey,
  refusalText,
} from "../../shell/action-result";
import {
  dropResume,
  freshSignInUrl,
  pruneResumes,
  readResume,
  resumeMaxAgeMs,
  saveResume,
  stripResumeParam,
} from "../../shell/resume";
import {
  exportDialog,
  exportDownloadHref,
  exportRow,
  isExportReady,
  type ExportDialogData,
  type ExportRowData,
  type ExportScope,
} from "../../views/export/export-row";
import {
  readExportAction,
  readExportByScopeAction,
  startExportAction,
} from "../actions/exports";
import { networkResult } from "./network-result";

type FreshResumeEntry = {
  readonly action: "startSpaceExport" | "startNamespaceExport";
  readonly args: { readonly namespace: string; readonly space?: string };
  readonly key: string;
  readonly personId: string;
  readonly made: number;
};

type PendingAttempt = {
  readonly key: string;
  readonly resume?: FreshResumeEntry;
};

const maxTimeoutMs = 2_147_483_647;

function resumeActionFor(
  kind: ExportScope["kind"],
): FreshResumeEntry["action"] {
  return kind === "space" ? "startSpaceExport" : "startNamespaceExport";
}

function readFreshResume(
  resumeKey: string,
  kind: ExportScope["kind"],
  namespaceId: string,
  spaceId: string | undefined,
  nowMs: number,
): FreshResumeEntry | null {
  const expectedAction = resumeActionFor(kind);
  return readResume(
    resumeKey,
    (raw, expectedKey): raw is FreshResumeEntry => {
      if (typeof raw !== "object" || raw === null) return false;
      const parsed = raw as Partial<FreshResumeEntry>;
      return (
        parsed.action === expectedAction &&
        parsed.key === expectedKey &&
        parsed.args?.namespace === namespaceId &&
        parsed.args.space === spaceId &&
        typeof parsed.personId === "string" &&
        typeof parsed.made === "number"
      );
    },
    nowMs,
  );
}

export type UseExportOptions = {
  readonly scope: ExportScope;
  /** The namespace the page shows, where it may differ from the export's own. */
  readonly shownNamespaceId?: string;
  readonly initial: ExportRecord | null;
  readonly allowed: boolean;
  readonly webBase: string;
  readonly timeZone: string;
  readonly readAt: number;
  readonly editing?: boolean;
  readonly lock?: {
    readonly inFlightRef: RefObject<boolean>;
    readonly onPendingChange: (pending: boolean) => void;
    readonly pending: boolean;
  };
  readonly confirmation?: {
    readonly open: boolean;
    readonly error?: string;
    readonly onOpen: () => void;
    readonly onClose: () => void;
    readonly onError: (error: string | undefined) => void;
  };
};

export type UseExportResult = {
  readonly row: ExportRowData | undefined;
  readonly dialog:
    | (ExportDialogData & {
        readonly pending: boolean;
        readonly error?: string;
        readonly onConfirm: () => void;
        readonly onClose: () => void;
      })
    | undefined;
};

export function useExport({
  scope,
  shownNamespaceId,
  initial,
  allowed,
  webBase,
  timeZone,
  readAt,
  editing = false,
  lock,
  confirmation,
}: UseExportOptions): UseExportResult {
  const t = useTranslations();
  const locale = useLocale();
  const router = useRouter();
  const [record, setRecord] = useState<ExportRecord | null>(initial);
  const [conflict, setConflict] = useState<string | undefined>();
  const [error, setError] = useState<string | undefined>();
  const [prevInitial, setPrevInitial] = useState(initial);
  const [clearAttemptToken, setClearAttemptToken] = useState(0);
  const [localOpen, setLocalOpen] = useState(false);
  const [localConfirmError, setLocalConfirmError] = useState<
    string | undefined
  >();
  const [unansweredRetry, setUnansweredRetry] = useState(false);
  if (initial !== prevInitial) {
    // Compare against the displayed record so a poll finishing A never dismisses a failed replacement B.
    const settled =
      initial?.state === "running" ||
      (initial !== null &&
        (record === null ||
          initial.id !== record.id ||
          record.state === "running"));
    setPrevInitial(initial);
    setRecord(initial);
    if (initial?.state !== record?.state || initial?.id !== record?.id) {
      setConflict(undefined);
    }
    if (settled) {
      setError(undefined);
      setUnansweredRetry(false);
      if (!confirmation) {
        setLocalOpen(false);
        setLocalConfirmError(undefined);
      }
      setClearAttemptToken((count) => count + 1);
    }
  }
  const [pollError, setPollError] = useState(false);
  const [pollTick, setPollTick] = useState(0);
  const [now, setNow] = useState(readAt);

  const localInFlightRef = useRef(false);
  const [localPending, setLocalPending] = useState(false);
  const resumedRef = useRef(false);
  const pendingAttemptRef = useRef<PendingAttempt | undefined>(undefined);

  const inFlightRef = lock ? lock.inFlightRef : localInFlightRef;
  const pending = lock ? lock.pending : localPending;
  const setPending = lock ? lock.onPendingChange : setLocalPending;
  const isOpen = confirmation ? confirmation.open : localOpen;
  const confirmError = confirmation ? confirmation.error : localConfirmError;
  const openConfirm = confirmation
    ? confirmation.onOpen
    : () => {
        if (!localPending) setLocalOpen(true);
      };
  const dismissConfirm = confirmation
    ? confirmation.onClose
    : () => {
        setLocalOpen(false);
        setLocalConfirmError(undefined);
      };
  const closeConfirm = () => {
    if (!pending) dismissConfirm();
  };
  const setConfirmError = confirmation
    ? confirmation.onError
    : setLocalConfirmError;

  const scopeNamespace = scope.namespaceId;
  const scopeSpace = scope.kind === "space" ? scope.spaceId : undefined;
  const scopeKind = scope.kind;
  const ready = allowed && isExportReady(record, now);
  const runningExportId =
    allowed && record?.state === "running" ? record.id : undefined;
  const readyExpiresAt =
    allowed && ready && record?.state === "ready" ? record.expires_at : null;

  function clearPendingAttempt(key?: string) {
    const active = key ?? pendingAttemptRef.current?.key;
    if (active) dropResume(active);
    pendingAttemptRef.current = undefined;
    stripResumeParam();
  }

  const dismissSharedConfirmRef = useRef<(() => void) | undefined>(undefined);
  useEffect(() => {
    dismissSharedConfirmRef.current = confirmation?.onClose;
  });

  useEffect(() => {
    if (clearAttemptToken === 0) return;
    clearPendingAttempt();
    dismissSharedConfirmRef.current?.();
  }, [clearAttemptToken]);

  useEffect(() => {
    if (!runningExportId) return;
    let cancelled = false;
    const timer = window.setTimeout(
      () => {
        void networkResult(() =>
          readExportAction({
            kind: scopeKind,
            namespace: scopeNamespace,
            ...(scopeSpace !== undefined && { space: scopeSpace }),
            exportId: runningExportId,
          }),
        ).then((result) => {
          if (cancelled) return;
          if (result.ok) {
            setNow(Date.now());
            setPollError(false);
            setRecord(result.value);
            if (result.value.state === "running") {
              setPollTick((tick) => tick + 1);
            } else {
              clearPendingAttempt();
              setError(undefined);
              setUnansweredRetry(false);
            }
          } else if (
            result.code === "not_found.generic" ||
            result.code === "export.not_starter"
          ) {
            setPollError(false);
            setRecord(null);
          } else {
            setPollError(true);
            setPollTick((tick) => tick + 1);
          }
        });
      },
      pollError ? 5000 : 2000,
    );
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [
    runningExportId,
    scopeKind,
    scopeNamespace,
    scopeSpace,
    pollTick,
    pollError,
  ]);

  useEffect(() => {
    if (!readyExpiresAt) return;
    const updateNow = () => {
      setNow(Date.now());
    };
    const remaining = Date.parse(readyExpiresAt) - Date.now();
    const timer = window.setTimeout(
      updateNow,
      Math.min(Math.max(remaining, 0), maxTimeoutMs),
    );
    const onVisible = () => {
      if (document.visibilityState === "visible") updateNow();
    };
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", updateNow);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", updateNow);
    };
  }, [readyExpiresAt, now]);

  function showStartFailure(
    result: Parameters<typeof refusalText>[1],
    asRowError: boolean,
    keepRowError = false,
  ) {
    const detail =
      refusalText(t, result) ??
      t("web.dataExport.export.unavailable", { brand: t("brand") });
    if (asRowError) {
      setError(detail);
      dismissConfirm();
    } else {
      if (keepRowError) setError(detail);
      setConfirmError(detail);
    }
  }

  async function startExport(resumeArg?: FreshResumeEntry) {
    if (!allowed || inFlightRef.current) return;
    const attempt = resumeArg
      ? { key: resumeArg.key, resume: resumeArg }
      : pendingAttemptRef.current;
    if (attempt?.resume && Date.now() - attempt.resume.made >= resumeMaxAgeMs) {
      clearPendingAttempt(attempt.key);
      setUnansweredRetry(false);
      setError(undefined);
      setConfirmError(undefined);
      dismissConfirm();
      router.refresh();
      return;
    }
    const key = attempt?.key ?? newIdempotencyKey();
    const resume = attempt?.resume;
    pendingAttemptRef.current = { key, resume };
    inFlightRef.current = true;
    setPending(true);
    setError(undefined);
    setConfirmError(undefined);
    let navigating = false;
    try {
      const result = await networkResult(() =>
        startExportAction({
          kind: scopeKind,
          namespace: scopeNamespace,
          ...(scopeSpace !== undefined && { space: scopeSpace }),
          idempotencyKey: key,
          ...(resume && { expectedPersonId: resume.personId }),
        }),
      );
      const unanswered =
        !result.ok &&
        (("unanswered" in result && result.unanswered === true) ||
          result.messageKey === connectionMissingKey ||
          result.messageKey === noAnswerKey);
      if (unanswered) {
        setUnansweredRetry(true);
        showStartFailure(result, resumeArg !== undefined, true);
        return;
      }
      clearPendingAttempt(key);
      setUnansweredRetry(false);
      if (!result.ok) {
        if (
          !resume &&
          result.code === "session.fresh_sign_in_required" &&
          "key" in result &&
          result.key &&
          "personId" in result &&
          result.personId
        ) {
          const entry: FreshResumeEntry = {
            action: resumeActionFor(scopeKind),
            args:
              scopeSpace !== undefined
                ? { namespace: scopeNamespace, space: scopeSpace }
                : { namespace: scopeNamespace },
            key: result.key,
            personId: result.personId,
            made: Date.now(),
          };
          if (saveResume(entry)) {
            navigating = true;
            window.location.assign(
              freshSignInUrl(webBase, {
                resumeKey: result.key,
                purpose: "export",
              }),
            );
            return;
          }
        }
        if (result.code === "export.running") {
          const own = await networkResult(() =>
            readExportByScopeAction({
              kind: scopeKind,
              namespace: scopeNamespace,
              ...(scopeSpace !== undefined && { space: scopeSpace }),
            }),
          );
          setNow(Date.now());
          if (own.ok) {
            setRecord(own.value);
            setPollError(false);
            if (own.value.state === "running") {
              setConflict(undefined);
              setError(undefined);
              dismissConfirm();
              return;
            }
          } else if (
            own.code === "not_found.generic" ||
            own.code === "export.not_starter"
          ) {
            setPollError(false);
            setRecord(null);
          }
          setConflict(
            refusalText(t, result) ??
              t("web.dataExport.export.conflictFallback"),
          );
          dismissConfirm();
          return;
        }
        showStartFailure(result, resumeArg !== undefined);
        return;
      }
      setNow(Date.now());
      setConflict(undefined);
      setError(undefined);
      setPollError(false);
      setRecord(result.value);
      dismissConfirm();
    } finally {
      if (!navigating) {
        inFlightRef.current = false;
        setPending(false);
      }
    }
  }

  const startExportRef = useRef(startExport);
  useEffect(() => {
    startExportRef.current = startExport;
  });

  useEffect(() => {
    if (resumedRef.current) return;
    resumedRef.current = true;
    const nowMs = Date.now();
    pruneResumes(nowMs);
    const resumeKey = new URLSearchParams(window.location.search).get("resume");
    if (!resumeKey) return;
    const entry = readFreshResume(
      resumeKey,
      scopeKind,
      scopeNamespace,
      scopeSpace,
      nowMs,
    );
    if (!entry || !allowed) {
      dropResume(resumeKey);
      stripResumeParam();
      return;
    }
    pendingAttemptRef.current = { key: entry.key, resume: entry };
    void startExportRef.current(entry);
  }, [allowed, scopeKind, scopeNamespace, scopeSpace]);

  const fmt = formats(locale, timeZone);

  const row = allowed
    ? exportRow({
        t,
        fmt,
        scope,
        record,
        now,
        conflict,
        error,
        pollError,
        onStart: openConfirm,
        downloadHref:
          ready && record
            ? exportDownloadHref(webBase, record.id, scope, shownNamespaceId)
            : undefined,
        editing,
        retrying: unansweredRetry,
      })
    : undefined;

  const dialog =
    allowed && isOpen
      ? {
          ...exportDialog({ t, scope, ready, retrying: unansweredRetry }),
          pending,
          error: confirmError,
          onConfirm: () => {
            void startExport();
          },
          onClose: closeConfirm,
        }
      : undefined;

  return { row, dialog };
}
