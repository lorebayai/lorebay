"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { useRouter } from "next/navigation";
import { useEffect, useRef, useState } from "react";

import { routePath } from "../../routes";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import { freshSignInUrl, stripResumeParam } from "../../shell/resume";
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
import { useLocaleScope, type LocaleScope } from "./use-locale-scope";
import {
  useSecondStepSettings,
  type DeviceParts,
  type SecurityErrorState,
  type SecurityFeedbackState,
} from "./use-second-step-settings";

function formatDevice(t: Translate, { browser, system }: DeviceParts): string {
  if (browser && system)
    return t("web.account.security.device.browserOnSystem", {
      browser,
      system,
    });
  if (browser)
    return t("web.account.security.device.unknownSystem", { browser });
  if (system)
    return t("web.account.security.device.unknownBrowserOnSystem", { system });
  return t("web.account.security.device.unknownBrowser");
}

function errorFallback(
  t: Translate,
  fallback: "password" | "sign-out" | "two-step",
): string {
  switch (fallback) {
    case "password":
      return t("web.account.security.password.failed");
    case "sign-out":
      return t("web.account.security.signOut.failed");
    case "two-step":
      return t("web.account.security.twoStep.failed");
  }
}

function errorText(
  t: Translate,
  scope: LocaleScope,
  error?: SecurityErrorState,
): string | undefined {
  if (!error) return undefined;
  if (error.kind === "unconfirmed")
    return t("web.account.security.twoStep.unconfirmed");
  if (error.kind === "unconfirmed-codes")
    return t("web.account.security.twoStep.unconfirmedCodes");
  const detail = error.scope === scope ? error.detail : undefined;
  return (
    refusalText(t, { messageKey: error.messageKey, detail }) ??
    errorFallback(t, error.fallback)
  );
}

function feedbackText(
  t: Translate,
  scope: LocaleScope,
  feedback?: SecurityFeedbackState,
): string | undefined {
  if (!feedback) return undefined;
  switch (feedback.kind) {
    case "password-set":
      return t("web.account.security.password.setDone");
    case "password-changed":
      return t("web.account.security.password.changedDone");
    case "signed-out-elsewhere":
      return t("web.account.security.signOut.signedOutElsewhere");
    case "signed-out-device":
      return t("web.account.security.signOut.signedOutDevice", {
        device: formatDevice(t, feedback.device),
      });
    case "signed-out-browser":
      return t("web.account.security.signOut.signedOutBrowser");
    case "only-browser":
      return t("web.account.security.signOut.onlyBrowser");
    case "already-ended":
      return t("web.account.security.signOut.alreadyEnded");
    case "two-step-emailed":
      return t("web.account.security.twoStep.emailed");
    case "two-step-off":
      return feedback.emailed
        ? `${t("web.account.security.twoStep.turnedOff")} ${t("web.account.security.twoStep.emailed")}`
        : t("web.account.security.twoStep.turnedOff");
    case "refusal": {
      const detail = feedback.scope === scope ? feedback.detail : undefined;
      return (
        refusalText(t, { messageKey: feedback.messageKey, detail }) ??
        errorFallback(t, feedback.fallback)
      );
    }
  }
}

export function SettingsSecurityClient({
  viewerId,
  title,
  initialMethods,
  initialBrowsers,
  deviceInfo,
  showSecurityEmails,
  supportsSecondStep,
  passwordChangeEnabled,
  passwordStoreHosted,
  passwordRule,
  resumePasswordKey,
  authenticator,
  requiredBy,
  codeRule,
}: {
  viewerId: string;
  title: string;
  initialMethods: readonly SecurityMethod[];
  initialBrowsers: readonly BrowserSession[];
  deviceInfo?: Readonly<Record<string, DeviceParts>>;
  showSecurityEmails: boolean;
  supportsSecondStep: boolean;
  passwordChangeEnabled: boolean;
  passwordStoreHosted?: boolean;
  passwordRule?: string;
  resumePasswordKey?: string;
  authenticator?: SecurityViewProps["authenticator"];
  requiredBy?: string;
  codeRule?: string;
}) {
  const t = useTranslations();
  const scope = useLocaleScope();
  const router = useRouter();
  const refresh = useAppRefresh();
  const [browsers, setBrowsers] = useState(initialBrowsers);
  const [prevInitial, setPrevInitial] = useState(initialBrowsers);
  if (prevInitial !== initialBrowsers) {
    setPrevInitial(initialBrowsers);
    setBrowsers(initialBrowsers);
  }
  const [dialog, setDialog] = useState<SecurityDialog | undefined>();
  const [dialogError, setDialogError] = useState<SecurityErrorState>();
  const [feedback, setFeedback] = useState<SecurityFeedbackState>();
  if (
    feedback?.kind === "refusal" &&
    feedback.scope &&
    feedback.scope !== scope
  ) {
    setFeedback({ ...feedback, detail: undefined, scope: undefined });
  }
  if (
    dialogError?.kind === "refusal" &&
    dialogError.scope &&
    dialogError.scope !== scope
  ) {
    setDialogError({ ...dialogError, detail: undefined, scope: undefined });
  }
  const pendingRetry = useRef<{ target: string; key: string } | null>(null);
  const passwordKeyRef = useRef<string | null>(null);
  const resumedKeyRef = useRef<string | null>(null);
  const uncertainPasswordRef = useRef<{ password: string; key: string } | null>(
    null,
  );
  const submittingRef = useRef(false);
  const resumedRef = useRef(false);
  const passwordIsNew =
    initialMethods.find((entry) => entry.method.kind === "password")?.set ===
    false;

  const returnPath = routePath("settings_security");
  const secondStep = useSecondStepSettings({
    viewerId,
    codeRule,
    showSecurityEmails,
    scope,
    dialog,
    setDialog,
    setFeedback,
    setError: setDialogError,
  });

  useEffect(() => {
    if (resumedRef.current) return;
    const resumeKey = new URL(window.location.href).searchParams.get("resume");
    if (resumeKey !== null) stripResumeParam();
    if (!passwordChangeEnabled || !resumePasswordKey) return;
    let active = true;
    queueMicrotask(() => {
      if (!active || resumedRef.current) return;
      resumedRef.current = true;
      passwordKeyRef.current = resumePasswordKey;
      resumedKeyRef.current = resumePasswordKey;
      setDialog({
        kind: "password",
        isNew: passwordIsNew,
        passwordRule,
      });
    });
    return () => {
      active = false;
    };
  }, [passwordChangeEnabled, passwordIsNew, passwordRule, resumePasswordKey]);

  const closeDialog = () => {
    if (submittingRef.current || secondStep.busy()) return;
    pendingRetry.current = null;
    passwordKeyRef.current = null;
    resumedKeyRef.current = null;
    uncertainPasswordRef.current = null;
    setDialogError(undefined);
    setDialog(undefined);
    secondStep.closed();
  };

  const openChange = (change: SecurityChange) => {
    pendingRetry.current = null;
    passwordKeyRef.current = null;
    resumedKeyRef.current = null;
    uncertainPasswordRef.current = null;
    setFeedback(undefined);
    setDialogError(undefined);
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
    const uncertain = uncertainPasswordRef.current;
    const editedAfterUncertain =
      uncertain !== null && uncertain.password !== password;
    if (editedAfterUncertain) {
      uncertainPasswordRef.current = null;
      passwordKeyRef.current = null;
      resumedKeyRef.current = null;
    }
    const idempotencyKey =
      uncertain !== null && !editedAfterUncertain
        ? uncertain.key
        : (passwordKeyRef.current ?? newIdempotencyKey());
    const isResumedKey =
      resumedKeyRef.current !== null &&
      idempotencyKey === resumedKeyRef.current;
    submittingRef.current = true;
    setDialogError(undefined);
    setDialog((current) =>
      current?.kind === "password"
        ? { ...current, busy: true, error: undefined, errorIsRule: undefined }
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
          resumedKeyRef.current = null;
          uncertainPasswordRef.current = null;
          setDialog(undefined);
          setDialogError(undefined);
          setBrowsers((items) => items.filter((item) => item.current));
          setFeedback({ kind: isNew ? "password-set" : "password-changed" });
          router.refresh();
          return;
        }
        if (
          result.code === "session.fresh_sign_in_required" &&
          "held" in result &&
          result.held
        ) {
          uncertainPasswordRef.current = null;
          if (!isResumedKey) {
            window.location.assign(
              freshSignInUrl(webBase, { resumeKey: result.held.key }),
            );
            return;
          }
          passwordKeyRef.current = null;
          resumedKeyRef.current = null;
          setDialogError({
            kind: "refusal",
            messageKey: result.messageKey,
            detail: result.detail,
            fallback: "password",
            scope,
          });
          setDialog((current) =>
            current?.kind === "password"
              ? { ...current, busy: false }
              : current,
          );
          return;
        }
        if (result.code === "unavailable") {
          passwordKeyRef.current = null;
          uncertainPasswordRef.current = { password, key: idempotencyKey };
        } else if (
          !passwordStoreHosted &&
          (result.code === "validation.failed" ||
            result.code === "password.unchanged")
        ) {
          uncertainPasswordRef.current = null;
          passwordKeyRef.current = idempotencyKey;
        } else {
          passwordKeyRef.current = null;
          resumedKeyRef.current = null;
          uncertainPasswordRef.current = null;
        }
        setDialogError({
          kind: "refusal",
          messageKey: result.messageKey,
          detail: result.detail,
          fallback: "password",
          scope,
        });
        setDialog((current) =>
          current?.kind === "password"
            ? {
                ...current,
                busy: false,
                errorIsRule:
                  "errorIsRule" in result && Boolean(result.errorIsRule),
              }
            : current,
        );
      })
      .catch(() => {
        passwordKeyRef.current = null;
        uncertainPasswordRef.current = { password, key: idempotencyKey };
        setDialogError({
          kind: "refusal",
          messageKey: "web.account.security.password.unconfirmed",
          fallback: "password",
          scope,
        });
        setDialog((current) =>
          current?.kind === "password" ? { ...current, busy: false } : current,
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
    setDialogError(undefined);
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
          setDialogError(undefined);
          if (target === "others") {
            setBrowsers((items) => items.filter((item) => item.current));
            setFeedback({ kind: "signed-out-elsewhere" });
          } else {
            const parts = deviceInfo?.[target];
            setBrowsers((items) => items.filter((item) => item.id !== target));
            setFeedback(
              parts
                ? { kind: "signed-out-device", device: parts }
                : { kind: "signed-out-browser" },
            );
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
          setDialogError(undefined);
          setFeedback(
            result.messageKey || result.detail
              ? {
                  kind: "refusal",
                  messageKey: result.messageKey,
                  detail: result.detail,
                  fallback: "sign-out",
                  scope,
                }
              : {
                  kind:
                    result.code === "sign_out.only_browser"
                      ? "only-browser"
                      : "already-ended",
                },
          );
          router.refresh();
          return;
        }
        if (result.code === "unavailable") {
          pendingRetry.current = { target, key: idempotencyKey };
        } else {
          pendingRetry.current = null;
        }
        setDialogError({
          kind: "refusal",
          messageKey: result.messageKey,
          detail: result.detail,
          fallback: "sign-out",
          scope,
        });
        setDialog((current) =>
          current?.kind === "sign-out" || current?.kind === "sign-out-browser"
            ? { ...current, busy: false }
            : current,
        );
      })
      .catch(() => {
        pendingRetry.current = { target, key: idempotencyKey };
        setDialogError({
          kind: "refusal",
          messageKey: "web.account.security.signOut.failed",
          fallback: "sign-out",
          scope,
        });
        setDialog((current) =>
          current?.kind === "sign-out" || current?.kind === "sign-out-browser"
            ? { ...current, busy: false }
            : current,
        );
      })
      .finally(() => {
        submittingRef.current = false;
      });
  };

  const renderedError = errorText(t, scope, dialogError);
  let renderedDialog = dialog;
  if (renderedDialog && renderedError !== undefined) {
    if (
      renderedDialog.kind === "password" ||
      renderedDialog.kind === "sign-out" ||
      renderedDialog.kind === "sign-out-browser"
    ) {
      renderedDialog = { ...renderedDialog, error: renderedError };
    } else if (renderedDialog.kind === "setup") {
      renderedDialog = {
        ...renderedDialog,
        setup: {
          ...renderedDialog.setup,
          verification: {
            ...renderedDialog.setup.verification,
            message: renderedError,
          },
        },
      };
    } else if (
      renderedDialog.kind === "remove" ||
      renderedDialog.kind === "new"
    ) {
      renderedDialog = {
        ...renderedDialog,
        verification: {
          ...renderedDialog.verification,
          message: renderedError,
        },
      };
    }
  }

  return (
    <PersonalSection title={title}>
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
          dialog={renderedDialog}
          feedback={feedbackText(t, scope, feedback)}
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
