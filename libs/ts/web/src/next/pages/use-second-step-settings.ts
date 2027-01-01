"use client";

import { useRouter } from "next/navigation";
import { useRef, useState, type Dispatch, type SetStateAction } from "react";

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
import { useSecondStepLock } from "../../views/account/accounts/use-second-step-lock";
import { useAppRefresh } from "../../shell/navigation";

export type SecurityMessage = {
  messageKey?: WebMessageKey;
  detail?: string;
  fallback: "password" | "sign-out" | "two-step";
  locked?: boolean;
  retryAt?: string;
};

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
  const [startLock, setStartLock] =
    useState<Extract<SecurityFeedbackState, { kind: "refusal" }>>();
  const attempt = useRef(0);
  const issue = useRef(0);
  const emailed = showSecurityEmails
    ? ({ kind: "two-step-emailed" } as const)
    : undefined;
  const verification =
    dialog?.kind === "setup"
      ? dialog.setup.verification
      : dialog?.kind === "remove" ||
          dialog?.kind === "new" ||
          dialog?.kind === "fresh"
        ? dialog.verification
        : undefined;
  const lock = verification?.status === "locked" ? verification : undefined;
  useSecondStepLock(startLock?.retryAt, startLock, (expired) => {
    setStartLock((current) => (current === expired ? undefined : current));
  });
  useSecondStepLock(lock?.retryAt, lock, (expired) => {
    if (!expired || expired !== lock) return;
    setError((current) => (current?.locked ? undefined : current));
    setDialog((current) => {
      if (current?.kind === "setup" && current.setup.verification === expired)
        return {
          ...current,
          setup: { ...current.setup, verification: undefined },
        };
      if (
        (current?.kind === "remove" ||
          current?.kind === "new" ||
          current?.kind === "fresh") &&
        current.verification === expired
      )
        return { ...current, verification: undefined };
      return current;
    });
  });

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
    if (kind === "setup" && (startPending.current || startLock)) return;
    setError(undefined);
    if (kind !== "setup") {
      setDialog({ kind, codeRule });
      return;
    }
    startPending.current = true;
    setStarting(true);
    void run({ change: "start" }).then((result) => {
      startPending.current = false;
      setStarting(false);
      if (!result.ok || result.value.kind !== "set_up") {
        const locked = !result.ok && result.reason === "too_many_codes";
        const refusal = {
          kind: "refusal",
          messageKey: !result.ok ? result.messageKey : undefined,
          detail: !result.ok ? result.detail : undefined,
          fallback: "two-step",
          ...(locked && { locked: true }),
          ...(!result.ok &&
            result.retryAt !== undefined && { retryAt: result.retryAt }),
        } as const;
        if (locked) {
          setFeedback(undefined);
          setStartLock(refusal);
        } else {
          setFeedback(refusal);
        }
        if (result.ok || result.code !== "unavailable") router.refresh();
        return;
      }
      const { secret, uri, backupCodesOffered } = result.value;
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
              backupCodesOffered,
              codeRule,
              codeFormat,
            },
          },
      );
    });
  }

  function saved() {
    if (dialog?.kind !== "backup") return;
    if (dialog.stage === "authenticator-setup") {
      setDialog({ kind: "setup-done" });
      return;
    }
    setDialog(undefined);
    setError(undefined);
    setFeedback(emailed);
    refresh();
  }

  function done() {
    if (dialog?.kind !== "setup-done") return;
    unread.current = false;
    setDialog(undefined);
    setFeedback(undefined);
    refresh();
  }

  function submit(kind: "setup" | "remove" | "new", code: string) {
    if (pending.current) return;
    setError(undefined);
    if (dialog?.kind === "setup") setDialog({ ...dialog, busy: true });
    else showCode({ value: code, status: "verifying" });
    const change =
      kind === "setup" ? "finish" : kind === "remove" ? "off" : "new";
    pending.current = true;
    void run({ change, code }).then((result) => {
      pending.current = false;
      if (!result.ok || result.value.kind !== "done") {
        const unavailable = !result.ok && result.code === "unavailable";
        const lost = unavailable && !result.nothingRan && !result.storeRefused;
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
        const retryAt = locked ? result.retryAt : undefined;
        showCode({
          value: locked ? undefined : code,
          status: locked
            ? "locked"
            : !result.ok && result.reason === "wrong_code"
              ? "wrong"
              : "other",
          retryAt,
          attempt: ++attempt.current,
        });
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
      if (kind === "setup") {
        setDialog({ kind: "setup-done" });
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
    startLock,
    busy: () => pending.current,
    done,
  };
}
