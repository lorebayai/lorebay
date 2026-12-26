"use client";

import { useRouter } from "next/navigation";
import { useEffect, useRef, useState } from "react";

import { routePath } from "../../routes";
import { newIdempotencyKey } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import {
  dropResume,
  freshSignInUrl,
  pruneResumes,
  readResume,
  saveResume,
  stripResumeParam,
  type ResumeEntryBase,
} from "../../shell/resume";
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
import {
  changePasswordAction,
  deleteSessionAction,
} from "../actions/personal-settings";
import { networkResult } from "./network-result";
import { PersonalSection } from "./personal-section";
import { useSecondStepSettings } from "./use-second-step-settings";

type PasswordResumeEntry = ResumeEntryBase & {
  action: "changePassword";
  viewerId: string;
  isNew: boolean;
};

function isPasswordResumeEntry(
  raw: unknown,
  expectedKey: string,
): raw is PasswordResumeEntry {
  if (!raw || typeof raw !== "object") return false;
  const entry = raw as Record<string, unknown>;
  return (
    entry.action === "changePassword" &&
    entry.key === expectedKey &&
    typeof entry.viewerId === "string" &&
    typeof entry.isNew === "boolean" &&
    typeof entry.made === "number"
  );
}

export function SettingsSecurityClient({
  viewerId,
  initialMethods,
  initialBrowsers,
  showSecurityEmails,
  supportsSecondStep,
  passwordChangeEnabled,
  passwordRule,
  authenticator,
  requiredBy,
  codeRule,
}: {
  viewerId: string;
  initialMethods: readonly SecurityMethod[];
  initialBrowsers: readonly BrowserSession[];
  showSecurityEmails: boolean;
  supportsSecondStep: boolean;
  passwordChangeEnabled: boolean;
  passwordRule?: string;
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
  const passwordKeyRef = useRef<string | null>(null);
  const submittingRef = useRef(false);
  const resumedRef = useRef(false);

  const returnPath = routePath("settings_security");
  const secondStep = useSecondStepSettings({
    viewerId,
    codeRule,
    showSecurityEmails,
    dialog,
    setDialog,
    setFeedback,
  });

  useEffect(() => {
    if (resumedRef.current || !passwordChangeEnabled) return;
    resumedRef.current = true;
    pruneResumes();
    const resumeKey = new URL(window.location.href).searchParams.get("resume");
    if (!resumeKey) return;
    const entry = readResume(resumeKey, isPasswordResumeEntry);
    if (!entry || entry.viewerId !== viewerId) return;
    dropResume(entry.key);
    stripResumeParam();
    passwordKeyRef.current = entry.key;
    let active = true;
    queueMicrotask(() => {
      if (!active) return;
      setDialog({
        kind: "password",
        isNew: entry.isNew,
        passwordRule,
      });
    });
    return () => {
      active = false;
    };
  }, [passwordChangeEnabled, passwordRule, viewerId]);

  const closeDialog = () => {
    if (submittingRef.current || secondStep.busy()) return;
    pendingRetry.current = null;
    passwordKeyRef.current = null;
    setDialog(undefined);
    secondStep.closed();
  };

  const openChange = (change: SecurityChange) => {
    pendingRetry.current = null;
    passwordKeyRef.current = null;
    setFeedback(undefined);
    if (
      change.kind === "setup" ||
      change.kind === "remove" ||
      change.kind === "new"
    ) {
      secondStep.open(change.kind);
    } else if (change.kind === "password" && passwordChangeEnabled) {
      setDialog({
        kind: "password",
        isNew: change.isNew,
        passwordRule,
      });
    } else if (change.kind === "sign-out") {
      setDialog({ kind: "sign-out" });
    } else if (change.kind === "sign-out-browser") {
      setDialog({ kind: "sign-out-browser", session: change.session });
    }
  };

  const submitPassword = (password: string, webBase: string) => {
    if (submittingRef.current || !passwordChangeEnabled) return;
    const isNew = dialog?.kind === "password" ? dialog.isNew : false;
    const idempotencyKey =
      passwordKeyRef.current ??
      (pendingRetry.current?.target === "password"
        ? pendingRetry.current.key
        : newIdempotencyKey());
    submittingRef.current = true;
    setDialog((current) =>
      current?.kind === "password"
        ? { ...current, busy: true, error: undefined }
        : current,
    );
    void networkResult(() =>
      changePasswordAction({
        viewerId,
        idempotencyKey,
        returnPath,
        password,
      }),
    )
      .then((result) => {
        if (result.ok) {
          pendingRetry.current = null;
          passwordKeyRef.current = null;
          setDialog(undefined);
          setBrowsers((items) => items.filter((item) => item.current));
          setFeedback(
            isNew
              ? "Password set. Other browsers are signed out."
              : "Password changed. Other browsers are signed out.",
          );
          router.refresh();
          return;
        }
        if (
          result.code === "session.fresh_sign_in_required" &&
          "held" in result &&
          result.held
        ) {
          const entry: PasswordResumeEntry = {
            action: "changePassword",
            key: result.held.key,
            viewerId: result.held.person,
            isNew,
            made: Date.now(),
          };
          const saved = saveResume(entry);
          window.location.assign(
            freshSignInUrl(
              webBase,
              saved ? { resumeKey: result.held.key } : undefined,
            ),
          );
          return;
        }
        if (result.code === "unavailable") {
          pendingRetry.current = { target: "password", key: idempotencyKey };
        } else if (
          result.code === "validation.failed" ||
          result.code === "password.unchanged"
        ) {
          pendingRetry.current = null;
          passwordKeyRef.current = idempotencyKey;
        } else {
          pendingRetry.current = null;
          passwordKeyRef.current = null;
        }
        setDialog((current) =>
          current?.kind === "password"
            ? {
                ...current,
                busy: false,
                error:
                  result.detail ??
                  "We couldn’t change your password. Try again.",
              }
            : current,
        );
      })
      .catch(() => {
        pendingRetry.current = { target: "password", key: idempotencyKey };
        setDialog((current) =>
          current?.kind === "password"
            ? {
                ...current,
                busy: false,
                error: "We couldn’t change your password. Try again.",
              }
            : current,
        );
      })
      .finally(() => {
        submittingRef.current = false;
      });
  };

  const handleSubmit = (submission: SecuritySubmission, webBase: string) => {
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
    if (submission.kind === "password") {
      submitPassword(submission.password, webBase);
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

    void networkResult(() =>
      deleteSessionAction({
        viewerId,
        idempotencyKey,
        returnPath,
        target,
      }),
    )
      .then((result) => {
        if (result.ok) {
          pendingRetry.current = null;
          setDialog(undefined);
          if (target === "others") {
            setBrowsers((items) => items.filter((item) => item.current));
            setFeedback("Signed out everywhere else.");
          } else {
            const label = browsers.find((item) => item.id === target)?.name;
            setBrowsers((items) => items.filter((item) => item.id !== target));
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
      {({ compact, offline, frame, guardChange, webBase }) => (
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
          onSubmit={(submission) => {
            handleSubmit(submission, webBase);
          }}
          onRetry={refresh}
          onBack={refresh}
        />
      )}
    </PersonalSection>
  );
}
