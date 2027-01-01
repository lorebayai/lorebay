"use client";

import { useLocale, useTranslations } from "#translator";
import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { isRedirectError } from "next/dist/client/components/redirect-error";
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
import {
  formatSecondStepRetry,
  useSecondStepClock,
} from "./use-second-step-clock";
import {
  useSecondStepSettings,
  type SecurityFeedbackState,
  type SecurityMessage,
} from "./use-second-step-settings";

export type SecurityBrowser = Omit<BrowserSession, "name"> & {
  browser?: string;
  system?: string;
};

function formatDevice(
  t: Translate,
  { browser, system }: Pick<SecurityBrowser, "browser" | "system">,
): string {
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

function lockedText(
  t: Translate,
  format: Formats,
  hasTimeZone: boolean,
  message: SecurityMessage,
): string {
  const retryTime = formatSecondStepRetry(format, hasTimeZone, message.retryAt);
  return retryTime
    ? t("web.account.signIn.locked", { retryTime })
    : t("web.account.security.code.lockedLater");
}

function messageText(
  t: Translate,
  format: Formats,
  hasTimeZone: boolean,
  message?: SecurityMessage,
): string | undefined {
  if (!message) return undefined;
  if (message.locked) return lockedText(t, format, hasTimeZone, message);
  const fallback =
    message.fallback === "password"
      ? "web.account.security.password.failed"
      : message.fallback === "sign-out"
        ? "web.account.security.signOut.failed"
        : "web.account.security.twoStep.failed";
  return refusalText(t, message) ?? t(fallback);
}

function feedbackText(
  t: Translate,
  format: Formats,
  hasTimeZone: boolean,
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
        device: formatDevice(t, feedback),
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
    case "refusal":
      if (feedback.locked) return lockedText(t, format, hasTimeZone, feedback);
      return (
        refusalText(t, feedback) ??
        t(
          feedback.code === "sign_out.only_browser"
            ? "web.account.security.signOut.onlyBrowser"
            : feedback.code === "not_found.generic"
              ? "web.account.security.signOut.alreadyEnded"
              : feedback.fallback === "two-step"
                ? "web.account.security.twoStep.failed"
                : "web.account.security.signOut.failed",
        )
      );
  }
}

export function SettingsSecurityClient({
  viewerId,
  title,
  initialMethods,
  initialBrowsers,
  showSecurityEmails,
  supportsSecondStep,
  passwordChangeEnabled,
  passwordStoreHosted,
  passwordRule,
  resumePasswordKey,
  authenticator,
  requiredBy,
  codeRule,
  codeFormat,
  timeZone,
}: {
  viewerId: string;
  title: string;
  initialMethods: readonly SecurityMethod[];
  initialBrowsers: readonly SecurityBrowser[];
  showSecurityEmails: boolean;
  supportsSecondStep: boolean;
  passwordChangeEnabled: boolean;
  passwordStoreHosted?: boolean;
  passwordRule?: string;
  resumePasswordKey?: string;
  authenticator?: SecurityViewProps["authenticator"];
  requiredBy?: string;
  codeRule?: string;
  codeFormat?: "six-digits";
  timeZone?: string;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const { format, hasTimeZone } = useSecondStepClock(locale, timeZone);
  const router = useRouter();
  const refresh = useAppRefresh();
  const [browsers, setBrowsers] = useState(initialBrowsers);
  const [prevInitial, setPrevInitial] = useState(initialBrowsers);
  if (prevInitial !== initialBrowsers) {
    setPrevInitial(initialBrowsers);
    setBrowsers(initialBrowsers);
  }
  const [dialog, setDialog] = useState<SecurityDialog | undefined>();
  const [dialogError, setDialogError] = useState<SecurityMessage>();
  const [feedback, setFeedback] = useState<SecurityFeedbackState>();
  const pendingRetry = useRef<{ target: string; key: string } | null>(null);
  const passwordKeyRef = useRef<string | null>(null);
  const resumedKeyRef = useRef<string | null>(null);
  const passwordUnconfirmedRef = useRef(false);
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
    codeFormat,
    showSecurityEmails,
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
      setDialog({ kind: "password", isNew: change.isNew, passwordRule });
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
        outcomeUnconfirmed: passwordUnconfirmedRef.current,
      }),
    )
      .then((result) => {
        if (result.ok) {
          passwordUnconfirmedRef.current = false;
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
              freshSignInUrl(webBase, {
                resumeKey: result.held.key,
                purpose: "change-password",
              }),
            );
            return;
          }
          passwordKeyRef.current = null;
          resumedKeyRef.current = null;
          setDialogError({
            messageKey: result.messageKey,
            detail: result.detail,
            fallback: "password",
          });
          setDialog((current) =>
            current?.kind === "password"
              ? { ...current, busy: false }
              : current,
          );
          return;
        }
        if (result.code === "unavailable") {
          passwordUnconfirmedRef.current = true;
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
          messageKey: result.messageKey,
          detail: result.detail,
          fallback: "password",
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
      .catch((error: unknown) => {
        // The action redirected to sign-in; its notice says what became of the save.
        if (isRedirectError(error)) return;
        passwordUnconfirmedRef.current = true;
        passwordKeyRef.current = null;
        uncertainPasswordRef.current = { password, key: idempotencyKey };
        setDialogError({
          messageKey: "web.account.security.password.unconfirmed",
          fallback: "password",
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
    if (submission.kind === "setup-done") {
      secondStep.done();
      return;
    }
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
            const removed = browsers.find((item) => item.id === target);
            setBrowsers((items) => items.filter((item) => item.id !== target));
            setFeedback(
              removed
                ? {
                    kind: "signed-out-device",
                    browser: removed.browser,
                    system: removed.system,
                  }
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
                  code: result.code,
                  messageKey: result.messageKey,
                  detail: result.detail,
                  fallback: "sign-out",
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
        pendingRetry.current =
          result.code === "unavailable"
            ? { target, key: idempotencyKey }
            : null;
        setDialogError({
          messageKey: result.messageKey,
          detail: result.detail,
          fallback: "sign-out",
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
          messageKey: "web.account.security.signOut.failed",
          fallback: "sign-out",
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

  const renderedError = messageText(t, format, hasTimeZone, dialogError);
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
            retryTime: formatSecondStepRetry(
              format,
              hasTimeZone,
              renderedDialog.setup.verification?.retryAt,
            ),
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
          browsers={browsers.map(({ browser, system, ...session }) => ({
            ...session,
            name: formatDevice(t, { browser, system }),
          }))}
          supportsSecondStep={supportsSecondStep}
          authenticator={authenticator}
          setupStarting={secondStep.starting}
          setupLocked={Boolean(secondStep.startLock)}
          setupLockMessage={feedbackText(
            t,
            format,
            hasTimeZone,
            secondStep.startLock,
          )}
          requiredBy={requiredBy}
          tokenCount={0}
          dialog={renderedDialog}
          feedback={feedbackText(t, format, hasTimeZone, feedback)}
          onOpen={openChange}
          onClose={closeDialog}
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
