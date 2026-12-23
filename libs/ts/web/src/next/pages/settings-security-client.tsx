"use client";

import { useRouter } from "next/navigation";
import { useRef, useState } from "react";

import { routePath } from "../../routes";
import { newIdempotencyKey } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import type {
  BrowserSession,
  SecurityChange,
  SecurityDialog,
  SecurityMethod,
  SecuritySubmission,
} from "../../views/account/accounts/sign-in-and-security/security-model";
import {
  SecurityView,
  type SecurityViewProps,
} from "../../views/account/accounts/sign-in-and-security/security-view";
import { deleteSessionAction } from "../actions/personal-settings";
import { networkResult } from "./network-result";
import { PersonalSection } from "./personal-section";
import { useSecondStepSettings } from "./use-second-step-settings";

export function SettingsSecurityClient({
  viewerId,
  initialMethods,
  initialBrowsers,
  showSecurityEmails,
  supportsSecondStep,
  authenticator,
  requiredBy,
  codeRule,
}: {
  viewerId: string;
  initialMethods: readonly SecurityMethod[];
  initialBrowsers: readonly BrowserSession[];
  showSecurityEmails: boolean;
  supportsSecondStep: boolean;
  authenticator?: SecurityViewProps["authenticator"];
  requiredBy?: string;
  codeRule?: string;
}) {
  const router = useRouter();
  const refresh = useAppRefresh();
  const [browsers, setBrowsers] = useState(initialBrowsers);
  const [prevInitial, setPrevInitial] = useState(initialBrowsers);
  if (prevInitial !== initialBrowsers) {
    setPrevInitial(initialBrowsers);
    setBrowsers(initialBrowsers);
  }
  const [dialog, setDialog] = useState<SecurityDialog | undefined>();
  const [feedback, setFeedback] = useState<string>();
  const pendingRetry = useRef<{ target: string; key: string } | null>(null);
  const submittingRef = useRef(false);

  const returnPath = routePath("settings_security");
  const secondStep = useSecondStepSettings({
    viewerId,
    codeRule,
    showSecurityEmails,
    dialog,
    setDialog,
    setFeedback,
  });

  const closeDialog = () => {
    if (submittingRef.current || secondStep.busy()) return;
    pendingRetry.current = null;
    setDialog(undefined);
    secondStep.closed();
  };

  const openChange = (change: SecurityChange) => {
    pendingRetry.current = null;
    setFeedback(undefined);
    if (
      change.kind === "setup" ||
      change.kind === "remove" ||
      change.kind === "new"
    ) {
      secondStep.open(change.kind);
    } else if (change.kind === "sign-out") {
      setDialog({ kind: "sign-out" });
    } else if (change.kind === "sign-out-browser") {
      setDialog({ kind: "sign-out-browser", session: change.session });
    }
  };

  const handleSubmit = (submission: SecuritySubmission) => {
    if (submission.kind === "backup-saved") {
      secondStep.saved();
      return;
    }
    if (
      submission.kind === "setup" ||
      submission.kind === "remove" ||
      submission.kind === "new"
    ) {
      secondStep.submit(submission.kind, submission.code);
      return;
    }
    if (
      submission.kind !== "sign-out" &&
      submission.kind !== "sign-out-browser"
    )
      return;
    if (submittingRef.current) return;
    const target = submission.kind === "sign-out" ? "others" : submission.id;
    const idempotencyKey =
      pendingRetry.current?.target === target
        ? pendingRetry.current.key
        : newIdempotencyKey();

    submittingRef.current = true;
    if (dialog?.kind === "sign-out" || dialog?.kind === "sign-out-browser") {
      setDialog({ ...dialog, busy: true, error: undefined });
    }

    void networkResult(
      () =>
        deleteSessionAction({
          viewerId,
          idempotencyKey,
          returnPath,
          target,
        }),
      "We couldn’t end that sign-in. Try again.",
    )
      .then((result) => {
        if (result.ok) {
          pendingRetry.current = null;
          setDialog(undefined);
          if (target === "others") {
            setBrowsers((items) =>
              items.map((item) =>
                item.current ? item : { ...item, live: false },
              ),
            );
            setFeedback("Signed out everywhere else.");
          } else {
            const label = browsers.find((item) => item.id === target)?.name;
            setBrowsers((items) =>
              items.map((item) =>
                item.id === target ? { ...item, live: false } : item,
              ),
            );
            setFeedback(label ? `Signed out ${label}.` : "Browser signed out.");
          }
          router.refresh();
          return;
        }
        if (
          result.code === "not_found.generic" ||
          result.code === "sign_out.only_browser"
        ) {
          pendingRetry.current = null;
          setDialog(undefined);
          setFeedback(
            result.detail ??
              (result.code === "sign_out.only_browser"
                ? "This is the only browser signed in."
                : "That sign-in has already ended."),
          );
          router.refresh();
          return;
        }
        if (result.code === "unavailable") {
          pendingRetry.current = { target, key: idempotencyKey };
        } else {
          pendingRetry.current = null;
        }
        setDialog((current) =>
          current?.kind === "sign-out" || current?.kind === "sign-out-browser"
            ? {
                ...current,
                busy: false,
                error:
                  result.detail ?? "We couldn’t end that sign-in. Try again.",
              }
            : current,
        );
      })
      .catch(() => {
        pendingRetry.current = { target, key: idempotencyKey };
        setDialog((current) =>
          current?.kind === "sign-out" || current?.kind === "sign-out-browser"
            ? {
                ...current,
                busy: false,
                error: "We couldn’t end that sign-in. Try again.",
              }
            : current,
        );
      })
      .finally(() => {
        submittingRef.current = false;
      });
  };

  return (
    <PersonalSection title="Sign-in & security">
      {({ compact, offline, frame, guardChange }) => (
        <SecurityView
          compact={compact}
          frame={frame}
          guardChange={guardChange}
          state={offline ? "offline" : "ready"}
          methods={initialMethods}
          browsers={browsers}
          supportsSecondStep={supportsSecondStep}
          authenticator={authenticator}
          setupStarting={secondStep.starting}
          requiredBy={requiredBy}
          tokenCount={0}
          showSecurityEmails={showSecurityEmails}
          dialog={dialog}
          feedback={feedback}
          onOpen={openChange}
          onClose={closeDialog}
          onQrOpenChange={secondStep.setQrOpen}
          onSubmit={handleSubmit}
          onRetry={refresh}
          onBack={refresh}
        />
      )}
    </PersonalSection>
  );
}
