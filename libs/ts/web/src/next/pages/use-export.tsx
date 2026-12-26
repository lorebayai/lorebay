"use client";

import { useLocale, useTranslations } from "#translator";
import { formats } from "@lorebay/ui/format";
import { useEffect, useRef, useState, type RefObject } from "react";

import type { ExportRecord } from "../../api/exports";
import {
  connectionMissingKey,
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

function resumeActionFor(scope: ExportScope): FreshResumeEntry["action"] {
  return scope.kind === "space" ? "startSpaceExport" : "startNamespaceExport";
}

function readFreshResume(
  resumeKey: string,
  scope: ExportScope,
  nowMs: number,
): FreshResumeEntry | null {
  const expectedAction = resumeActionFor(scope);
  const expectedSpace = scope.kind === "space" ? scope.spaceId : undefined;
  return readResume(
    resumeKey,
    (raw, expectedKey): raw is FreshResumeEntry => {
      if (typeof raw !== "object" || raw === null) return false;
      const parsed = raw as Partial<FreshResumeEntry>;
      return (
        parsed.action === expectedAction &&
        parsed.key === expectedKey &&
        parsed.args?.namespace === scope.namespaceId &&
        parsed.args.space === expectedSpace &&
        typeof parsed.personId === "string" &&
        typeof parsed.made === "number"
      );
    },
    nowMs,
  );
}

export type UseExportOptions = {
  readonly scope: ExportScope;
  readonly initial: ExportRecord | null;
  readonly allowed: boolean;
  readonly webBase: string;
  readonly timeZone: string;
  readonly readAt: number;
  readonly editing?: boolean;
  readonly compact?: boolean;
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
  readonly record: ExportRecord | null;
  readonly ready: boolean;
  readonly running: boolean;
  readonly pending: boolean;
  readonly row: ExportRowData | undefined;
  readonly dialog:
    | (ExportDialogData & {
        readonly pending: boolean;
        readonly error?: string;
        readonly onConfirm: () => void;
        readonly onClose: () => void;
      })
    | undefined;
  readonly openConfirmation: () => void;
  readonly closeConfirmation: () => void;
};

export function useExport({
  scope,
  initial,
  allowed,
  webBase,
  timeZone,
  readAt,
  editing = false,
  compact = false,
  lock,
  confirmation,
}: UseExportOptions): UseExportResult {
  const t = useTranslations();
  const locale = useLocale();
  const [record, setRecord] = useState<ExportRecord | null>(initial);
  const [conflict, setConflict] = useState<string | undefined>();
  const [error, setError] = useState<string | undefined>();
  const [prevInitial, setPrevInitial] = useState(initial);
  if (initial !== prevInitial) {
    setPrevInitial(initial);
    setRecord(initial);
    setConflict(undefined);
    setError(undefined);
  }
  const [pollError, setPollError] = useState(false);
  const [pollTick, setPollTick] = useState(0);
  const [now, setNow] = useState(readAt);

  const localInFlightRef = useRef(false);
  const [localPending, setLocalPending] = useState(false);
  const [localOpen, setLocalOpen] = useState(false);
  const [localConfirmError, setLocalConfirmError] = useState<
    string | undefined
  >();
  const resumedRef = useRef(false);
  const activeResumeRef = useRef<FreshResumeEntry | undefined>(undefined);
  const idempotencyKeyRef = useRef<
    { signature: string; key: string } | undefined
  >(undefined);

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
  const runningExportId =
    allowed && record?.state === "running" ? record.id : undefined;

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

  function signatureForScope() {
    return JSON.stringify(
      scopeSpace !== undefined
        ? { kind: scopeKind, namespace: scopeNamespace, space: scopeSpace }
        : { kind: scopeKind, namespace: scopeNamespace },
    );
  }

  function keyForStart(resume?: FreshResumeEntry): string {
    const signature = signatureForScope();
    if (resume) {
      idempotencyKeyRef.current = { signature, key: resume.key };
      return resume.key;
    }
    if (idempotencyKeyRef.current?.signature === signature) {
      return idempotencyKeyRef.current.key;
    }
    const key = newIdempotencyKey();
    idempotencyKeyRef.current = { signature, key };
    return key;
  }

  async function startExport(resumeArg?: FreshResumeEntry) {
    if (!allowed || inFlightRef.current) return;
    let resume = resumeArg ?? activeResumeRef.current;
    if (resume && Date.now() - resume.made >= resumeMaxAgeMs) {
      dropResume(resume.key);
      stripResumeParam();
      activeResumeRef.current = undefined;
      idempotencyKeyRef.current = undefined;
      resume = undefined;
    }
    inFlightRef.current = true;
    const key = keyForStart(resume);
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
          result.messageKey === connectionMissingKey);
      if (resume) {
        if (unanswered) {
          activeResumeRef.current = resume;
          setError(
            refusalText(t, result) ??
              t("web.dataExport.export.unavailable", { brand: t("brand") }),
          );
          return;
        }
        activeResumeRef.current = undefined;
        dropResume(resume.key);
        stripResumeParam();
      } else if (!unanswered) {
        dropResume(key);
        stripResumeParam();
      }
      if (result.ok || !unanswered) {
        idempotencyKeyRef.current = undefined;
      }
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
            action: resumeActionFor(scope),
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
            const unchangedReady =
              record?.state === "ready" &&
              own.value.state === "ready" &&
              own.value.id === record.id;
            setRecord(own.value);
            setPollError(false);
            if (
              !unchangedReady &&
              (own.value.state === "running" || own.value.state === "ready")
            ) {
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
        const detail =
          refusalText(t, result) ??
          t("web.dataExport.export.unavailable", { brand: t("brand") });
        if (resume) {
          setError(detail);
          dismissConfirm();
        } else {
          setConfirmError(detail);
        }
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
    const scopeForResume: ExportScope =
      scopeKind === "space" && scopeSpace !== undefined
        ? {
            kind: "space",
            namespaceId: scopeNamespace,
            spaceId: scopeSpace,
            name: "",
          }
        : scopeKind === "personal"
          ? { kind: "personal", namespaceId: scopeNamespace }
          : { kind: "org", namespaceId: scopeNamespace, name: "" };
    const entry = readFreshResume(resumeKey, scopeForResume, nowMs);
    if (!entry || !allowed) {
      dropResume(resumeKey);
      stripResumeParam();
      return;
    }
    activeResumeRef.current = entry;
    void startExportRef.current(entry);
  }, [allowed, scopeKind, scopeNamespace, scopeSpace]);

  const ready = allowed && isExportReady(record, now);
  const running = allowed && record?.state === "running";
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
            ? exportDownloadHref(webBase, record.id, scope)
            : undefined,
        editing,
        compact,
      })
    : undefined;

  const dialog =
    allowed && isOpen
      ? {
          ...exportDialog({ t, scope, ready }),
          pending,
          error: confirmError,
          onConfirm: () => {
            void startExport();
          },
          onClose: closeConfirm,
        }
      : undefined;

  return {
    record,
    ready,
    running,
    pending,
    row,
    dialog,
    openConfirmation: openConfirm,
    closeConfirmation: closeConfirm,
  };
}
