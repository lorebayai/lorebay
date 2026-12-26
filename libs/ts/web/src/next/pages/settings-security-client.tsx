"use client";

import { useTranslations } from "#translator";
import { useRouter } from "next/navigation";
import { useEffect, useRef, useState } from "react";

import type { WebMessageKey } from "../../../messages";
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
import { useSecondStepSettings } from "./use-second-step-settings";

type PasswordRefusal = {
  messageKey?: WebMessageKey;
  detail?: string;
  scope?: LocaleScope;
};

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
}: {
  viewerId: string;
  title: string;
  initialMethods: readonly SecurityMethod[];
  initialBrowsers: readonly BrowserSession[];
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
  const [feedback, setFeedback] = useState<string | { key: WebMessageKey }>();
  const [passwordRefusal, setPasswordRefusal] = useState<PasswordRefusal>();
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
    dialog,
    setDialog,
    setFeedback,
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
      });
    });
    return () => {
      active = false;
    };
  }, [passwordChangeEnabled, passwordIsNew, resumePasswordKey]);

  const closeDialog = () => {
    if (submittingRef.current || secondStep.busy()) return;
    pendingRetry.current = null;
    passwordKeyRef.current = null;
    resumedKeyRef.current = null;
    uncertainPasswordRef.current = null;
    setDialog(undefined);
    setPasswordRefusal(undefined);
    secondStep.closed();
  };

  const openChange = (change: SecurityChange) => {
    pendingRetry.current = null;
    passwordKeyRef.current = null;
    resumedKeyRef.current = null;
    uncertainPasswordRef.current = null;
    setFeedback(undefined);
    setPasswordRefusal(undefined);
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
    setPasswordRefusal(undefined);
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
          setBrowsers((items) => items.filter((item) => item.current));
          setFeedback({
            key: isNew
              ? "web.account.security.password.setDone"
              : "web.account.security.password.changedDone",
          });
          router.refresh();
          return;
        }
        const refusal = {
          messageKey: result.messageKey,
          detail: result.detail,
          scope,
        };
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
          setPasswordRefusal(refusal);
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
        setPasswordRefusal(refusal);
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
        setPasswordRefusal({
          messageKey: "web.account.security.password.unconfirmed",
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

  const passwordDetailIsCurrent = passwordRefusal?.scope === scope;
  const currentDialog =
    dialog?.kind === "password"
      ? {
          ...dialog,
          passwordRule,
          errorIsRule: passwordDetailIsCurrent && dialog.errorIsRule,
          error: passwordRefusal
            ? (refusalText(t, {
                messageKey: passwordRefusal.messageKey,
                detail: passwordDetailIsCurrent
                  ? passwordRefusal.detail
                  : undefined,
              }) ?? t("web.account.security.password.failed"))
            : undefined,
        }
      : dialog;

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
          dialog={currentDialog}
          feedback={typeof feedback === "object" ? t(feedback.key) : feedback}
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
