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
import { useAppRefresh } from "../../shell/navigation";
import type { LocaleScope } from "./use-locale-scope";

export type DeviceParts = { browser?: string; system?: string };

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
  | { kind: "signed-out-device"; device: DeviceParts }
  | { kind: "two-step-off"; emailed: boolean }
  | {
      kind: "refusal";
      messageKey?: WebMessageKey;
      detail?: string;
      fallback: "sign-out" | "two-step";
      scope?: LocaleScope;
    };

export type SecurityErrorState =
  | { kind: "unconfirmed" }
  | { kind: "unconfirmed-codes" }
  | {
      kind: "refusal";
      messageKey?: WebMessageKey;
      detail?: string;
      fallback: "password" | "sign-out" | "two-step";
      scope?: LocaleScope;
    };

/** Sign-in & security's two-step dialogs; the setup key and backup codes live only in the open dialog. */
export function useSecondStepSettings({
  viewerId,
  codeRule,
  showSecurityEmails,
  scope,
  dialog,
  setDialog,
  setFeedback,
  setError,
}: {
  viewerId: string;
  codeRule?: string;
  showSecurityEmails: boolean;
  scope: LocaleScope;
  dialog?: SecurityDialog;
  setDialog: Dispatch<SetStateAction<SecurityDialog | undefined>>;
  setFeedback: (feedback: SecurityFeedbackState | undefined) => void;
  setError: (error: SecurityErrorState | undefined) => void;
}) {
  const router = useRouter();
  const refresh = useAppRefresh();
  const pending = useRef(false);
  const startPending = useRef(false);
  // A refresh with the connection down replaces the page, so it waits for the dialog to close.
  const unread = useRef(false);
  const [starting, setStarting] = useState(false);
  const issue = useRef(0);
  const emailed = showSecurityEmails
    ? ({ kind: "two-step-emailed" } as const)
    : undefined;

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
        setFeedback({
          kind: "refusal",
          messageKey: !result.ok ? result.messageKey : undefined,
          detail: !result.ok ? result.detail : undefined,
          fallback: "two-step",
          scope,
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
            },
          },
      );
    });
  }

  function saved() {
    setDialog(undefined);
    setError(undefined);
    setFeedback(emailed);
    // Setting up signed the other browsers out.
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
        const lost = unavailable && !result.nothingRan;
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
            ? { kind: kind === "new" ? "unconfirmed-codes" : "unconfirmed" }
            : {
                kind: "refusal",
                messageKey: !result.ok ? result.messageKey : undefined,
                detail: !result.ok ? result.detail : undefined,
                fallback: "two-step",
                scope,
              },
        );
        showCode({ value: code, status: "wrong" });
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
