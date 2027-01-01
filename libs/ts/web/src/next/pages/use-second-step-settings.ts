"use client";

import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { useRouter } from "next/navigation";
import {
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";

import type { WebMessageKey } from "../../../messages";
import type {
  CodeFeedback,
  SecurityDialog,
} from "../../views/account/accounts/sign-in-and-security/security-model";
import {
  secondStepSettingsAction,
  type SecondStepChange,
  type SecondStepSettingsResult,
} from "../actions/second-step-settings";
import { networkResult } from "./network-result";
import { useAppRefresh } from "../../shell/navigation";

export type SecurityMessage = {
  messageKey?: WebMessageKey;
  detail?: string;
  fallback: "password" | "sign-out" | "two-step";
  locked?: boolean;
  retryAt?: string;
};

/** Rounds a valid ISO timestamp up to the next minute so retrying at the shown time isn't refused. */
export function nextMinuteMs(retryAt: string): number | undefined {
  const parsed = Date.parse(retryAt);
  if (!Number.isFinite(parsed)) return undefined;
  return Math.ceil(parsed / 60_000) * 60_000;
}

/** Formats a lock retry timestamp in the viewer's zone, or UTC with a suffix when none is available. */
export function formatLockedRetry(
  t: Translate,
  format: Formats,
  hasTimeZone: boolean,
  retryAt: string,
  key: "web.account.signIn.locked" | "web.account.secondStep.locked",
): string | undefined {
  const at = nextMinuteMs(retryAt);
  if (at === undefined) return undefined;
  const clock =
    format.isoDay(at) === format.isoDay(Date.now())
      ? format.time(at)
      : format.dateTime(at, { dateStyle: "medium", timeStyle: "short" });
  const retryTime = hasTimeZone ? clock : `${clock} UTC`;
  return t(key, { retryTime });
}

export type SecurityFeedbackState =
  | {
      kind:
        | "password-set"
        | "password-changed"
        | "signed-out-elsewhere"
        | "signed-out-browser"
        | "only-browser"
        | "already-ended"
        | "two-step-emailed";
    }
  | { kind: "signed-out-device"; browser?: string; system?: string }
  | { kind: "two-step-off"; emailed: boolean }
  | ({ kind: "refusal"; code?: string } & SecurityMessage);

/** Sign-in & security's two-step dialogs; the setup key and backup codes live only in the open dialog. */
export function useSecondStepSettings({
  viewerId,
  codeRule,
  codeFormat,
  showSecurityEmails,
  dialog,
  setDialog,
  setFeedback,
  setError,
}: {
  viewerId: string;
  codeRule?: string;
  codeFormat?: "six-digits";
  showSecurityEmails: boolean;
  dialog?: SecurityDialog;
  setDialog: Dispatch<SetStateAction<SecurityDialog | undefined>>;
  setFeedback: (feedback: SecurityFeedbackState | undefined) => void;
  setError: Dispatch<SetStateAction<SecurityMessage | undefined>>;
}) {
  const router = useRouter();
  const refresh = useAppRefresh();
  const pending = useRef(false);
  const startPending = useRef(false);
  // A refresh with the connection down replaces the page, so it waits for the dialog to close.
  const unread = useRef(false);
  const [starting, setStarting] = useState(false);
  const [lockUntil, setLockUntil] = useState<number>();
  const issue = useRef(0);
  const emailed = showSecurityEmails
    ? ({ kind: "two-step-emailed" } as const)
    : undefined;
  const lockOpen =
    dialog?.kind === "setup"
      ? dialog.setup.verification?.status === "locked"
      : dialog?.kind === "remove" || dialog?.kind === "new"
        ? dialog.verification?.status === "locked"
        : false;

  useEffect(() => {
    if (!lockOpen || lockUntil === undefined) return;
    let timer: number | undefined;
    const maxDelay = 2_147_483_647;
    const tick = () => {
      const remaining = lockUntil - Date.now();
      if (remaining > 0) {
        timer = window.setTimeout(tick, Math.min(remaining, maxDelay));
        return;
      }
      setLockUntil(undefined);
      setError((current) => (current?.locked ? undefined : current));
      setDialog((current) => {
        if (current?.kind === "setup") {
          if (current.setup.verification?.status !== "locked") return current;
          return {
            ...current,
            setup: { ...current.setup, verification: undefined },
          };
        }
        if (current?.kind === "remove" || current?.kind === "new") {
          if (current.verification?.status !== "locked") return current;
          return { ...current, verification: undefined };
        }
        return current;
      });
    };
    timer = window.setTimeout(
      tick,
      Math.max(0, Math.min(lockUntil - Date.now(), maxDelay)),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [lockOpen, lockUntil, setDialog, setError]);

  function run(change: SecondStepChange): Promise<SecondStepSettingsResult> {
    return networkResult(() =>
      secondStepSettingsAction({ viewerId, ...change }),
    ).catch(() => ({
      ok: false as const,
      code: "unavailable",
      messageKey: "web.account.security.twoStep.failed" as const,
    }));
  }

  function showCode(verification: CodeFeedback) {
    setDialog((current) => {
      if (current?.kind === "setup")
        return {
          ...current,
          busy: false,
          setup: { ...current.setup, verification },
        };
      return current?.kind === "remove" || current?.kind === "new"
        ? { ...current, verification }
        : current;
    });
  }

  function open(kind: "setup" | "remove" | "new") {
    setError(undefined);
    setLockUntil(undefined);
    if (kind !== "setup") {
      setDialog({ kind, codeRule });
      return;
    }
    if (startPending.current) return;
    startPending.current = true;
    setStarting(true);
    void run({ change: "start" }).then((result) => {
      startPending.current = false;
      setStarting(false);
      if (!result.ok || result.value.kind !== "set_up") {
        const locked = !result.ok && result.reason === "too_many_codes";
        setFeedback({
          kind: "refusal",
          messageKey: !result.ok ? result.messageKey : undefined,
          detail: !result.ok ? result.detail : undefined,
          fallback: "two-step",
          ...(locked && { locked: true }),
          ...(!result.ok &&
            result.retryAt !== undefined && { retryAt: result.retryAt }),
        });
        if (result.ok || result.code !== "unavailable") router.refresh();
        return;
      }
      const { secret, uri } = result.value;
      const app = URL.parse(uri)?.protocol === "otpauth:" ? uri : undefined;
      // A dialog opened while the setup started stays.
      setDialog(
        (current) =>
          current ?? {
            kind: "setup",
            setup: {
              key: secret,
              qrPayload: app,
              authenticatorHref: app,
              codeRule,
              codeFormat,
            },
          },
      );
    });
  }

  function saved() {
    setDialog(undefined);
    setError(undefined);
    setLockUntil(undefined);
    setFeedback(emailed);
    // Setting up signed the other browsers out.
    refresh();
  }

  function submit(kind: "setup" | "remove" | "new", code: string) {
    if (pending.current) return;
    setError(undefined);
    setLockUntil(undefined);
    if (dialog?.kind === "setup") setDialog({ ...dialog, busy: true });
    else showCode({ value: code, status: "verifying" });
    const change =
      kind === "setup" ? "finish" : kind === "remove" ? "off" : "new";
    pending.current = true;
    void run({ change, code }).then((result) => {
      pending.current = false;
      if (!result.ok || result.value.kind !== "done") {
        const unavailable = !result.ok && result.code === "unavailable";
        const lost = unavailable && !result.nothingRan;
        const locked = !result.ok && result.reason === "too_many_codes";
        if (lost) {
          unread.current = true;
          setDialog((current) =>
            current?.kind === "remove" || current?.kind === "new"
              ? { ...current, unconfirmed: true }
              : current,
          );
        }
        setError(
          lost
            ? {
                messageKey:
                  kind === "new"
                    ? "web.account.security.twoStep.unconfirmedCodes"
                    : "web.account.security.twoStep.unconfirmed",
                fallback: "two-step",
              }
            : {
                messageKey: !result.ok ? result.messageKey : undefined,
                detail: !result.ok ? result.detail : undefined,
                fallback: "two-step",
                ...(locked && { locked: true }),
                ...(!result.ok &&
                  result.retryAt !== undefined && { retryAt: result.retryAt }),
              },
        );
        const until =
          !lost && locked && result.retryAt
            ? nextMinuteMs(result.retryAt)
            : undefined;
        const activeLock =
          !lost && locked && (until === undefined || until > Date.now());
        setLockUntil(activeLock && until !== undefined ? until : undefined);
        showCode({ value: code, status: activeLock ? "locked" : "wrong" });
        if (!unavailable) router.refresh();
        return;
      }
      const { codes } = result.value;
      if (codes?.length) {
        issue.current += 1;
        setDialog({
          kind: "backup",
          codes: { id: String(issue.current), values: codes },
          stage: kind === "setup" ? "authenticator-setup" : undefined,
        });
        return;
      }
      setDialog(undefined);
      setFeedback(
        kind === "remove"
          ? { kind: "two-step-off", emailed: showSecurityEmails }
          : emailed,
      );
      router.refresh();
    });
  }

  function closed() {
    setLockUntil(undefined);
    if (!unread.current) return;
    unread.current = false;
    refresh();
  }

  return {
    open,
    closed,
    submit,
    saved,
    starting,
    busy: () => pending.current,
    setQrOpen: (qrOpen: boolean) => {
      setDialog((current) =>
        current?.kind === "setup"
          ? { ...current, setup: { ...current.setup, qrOpen } }
          : current,
      );
    },
  };
}
