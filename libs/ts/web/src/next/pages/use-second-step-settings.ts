"use client";

import { useRouter } from "next/navigation";
import { useRef, type Dispatch, type SetStateAction } from "react";

import type {
  CodeFeedback,
  SecurityDialog,
} from "../../views/account/accounts/sign-in-and-security/security-model";
import {
  secondStepSettingsAction,
  type SecondStepChange,
} from "../actions/second-step-settings";
import { networkResult } from "./network-result";

const failed = "We couldn’t change two-step sign-in. Try again.";

/** Sign-in & security's two-step dialogs; the setup key and backup codes live only in the open dialog. */
export function useSecondStepSettings({
  viewerId,
  codeRule,
  showSecurityEmails,
  dialog,
  setDialog,
  setFeedback,
}: {
  viewerId: string;
  codeRule?: string;
  showSecurityEmails: boolean;
  dialog?: SecurityDialog;
  setDialog: Dispatch<SetStateAction<SecurityDialog | undefined>>;
  setFeedback: (feedback: string | undefined) => void;
}) {
  const router = useRouter();
  const pending = useRef(false);
  const issue = useRef(0);
  const emailed = showSecurityEmails
    ? "A security email is on its way."
    : undefined;

  function run(change: SecondStepChange) {
    pending.current = true;
    return networkResult(
      () => secondStepSettingsAction({ viewerId, ...change }),
      failed,
    )
      .catch(() => ({
        ok: false as const,
        code: "unavailable",
        detail: failed,
      }))
      .finally(() => {
        pending.current = false;
      });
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
    if (kind !== "setup") {
      setDialog({ kind, codeRule });
      return;
    }
    if (pending.current) return;
    void run({ change: "start" }).then((result) => {
      if (!result.ok || result.value.kind !== "set_up") {
        setFeedback((!result.ok && result.detail) || failed);
        return;
      }
      const { secret, uri } = result.value;
      const app = URL.parse(uri)?.protocol === "otpauth:" ? uri : undefined;
      setDialog({
        kind: "setup",
        setup: {
          key: secret,
          qrPayload: app,
          authenticatorHref: app,
          codeRule,
        },
      });
    });
  }

  function saved() {
    setDialog(undefined);
    setFeedback(emailed);
    // Setting up signed the other browsers out.
    router.refresh();
  }

  function submit(kind: "setup" | "remove" | "new", code: string) {
    if (pending.current) return;
    if (dialog?.kind === "setup") setDialog({ ...dialog, busy: true });
    else showCode({ value: code, status: "verifying" });
    const change =
      kind === "setup" ? "finish" : kind === "remove" ? "off" : "new";
    void run({ change, code }).then((result) => {
      if (!result.ok || result.value.kind !== "done") {
        showCode({
          value: code,
          status: "wrong",
          message: (!result.ok && result.detail) || failed,
        });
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
          ? ["Two-step sign-in is off.", emailed].filter(Boolean).join(" ")
          : emailed,
      );
      router.refresh();
    });
  }

  return {
    open,
    submit,
    saved,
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
