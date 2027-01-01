"use client";

import { useLocale, useTranslations } from "#translator";
import { formats } from "@lorebay/ui/format";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type SubmitEvent,
} from "react";

import { refusalText } from "../../shell/action-result";
import { SignOutGuard } from "../../shell/sign-out-guard";
import { useSignOutRedirect } from "../../shell/sign-out-signal";
import { LanguageSlotContext } from "../../views/account/accounts/language-slot";
import { AuthenticatorSetupView } from "../../views/account/accounts/sign-in-and-security/security-dialogs";
import {
  SaveBackupCodesView,
  SecondStepView,
  SetUpAgainView,
} from "../../views/account/accounts/sign-in/second-step-view";
import type { SecondStepResult } from "../actions/second-step";
import {
  DocumentContinuation,
  HiddenFields,
  refusalNotice,
  useHydrated,
} from "../auth/auth-forms";
import { useAuthSubmission } from "../auth/use-auth-submission";
import { formatLockedRetry, nextMinuteMs } from "./use-second-step-settings";

type Props = {
  webBase: string;
  userId: string;
  returnPath: string;
  action: (
    previous: SecondStepResult | null,
    form: FormData,
  ) => Promise<SecondStepResult>;
  method: "authenticator" | "backup";
  methodHref: string;
  backHref?: string;
  nextHref: string;
  step: "code" | "setup";
  codeRules?: {
    authenticator: string;
    backup: string;
    authenticatorFormat?: "six-digits";
  };
};

const phoneMedia = "(width <= 640px)";

function subscribePhone(notify: () => void) {
  const media = matchMedia(phoneMedia);
  media.addEventListener("change", notify);
  return () => {
    media.removeEventListener("change", notify);
  };
}

export function SecondStepClient({
  webBase,
  userId,
  returnPath,
  action,
  method,
  methodHref,
  backHref,
  nextHref,
  step,
  codeRules,
}: Props) {
  const t = useTranslations();
  const format = formats(useLocale(), "UTC");
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action);
  const hydrated = useHydrated();
  const phone = useSyncExternalStore(
    subscribePhone,
    () => matchMedia(phoneMedia).matches,
    () => false,
  );
  const [qrOpen, setQrOpen] = useState(false);
  // An account store can answer `validation.failed` for a typed code too, not only for an empty one.
  const [sent, setSent] = useState("");
  const [expiredFor, setExpiredFor] = useState<SecondStepResult | null>(null);
  const [elapsedFor, setElapsedFor] = useState<SecondStepResult | null>(null);
  const value = result?.ok ? result.value : undefined;
  const codes = value?.kind === "backup_codes" ? value.codes : undefined;
  const signOut = useSignOutRedirect(webBase, {
    returnPath,
    reader: codes ? userId : undefined,
  });
  const setup = value?.kind === "set_up" ? value : result?.setup;
  const invalid = result?.ok === false && result.code === "validation.failed";
  const rawLocked = result?.ok === false && result.reason === "too_many_codes";
  const lockExpired = rawLocked && expiredFor === result;
  const lockVisible = rawLocked && !lockExpired;
  const lockElapsed = rawLocked && elapsedFor === result;
  const lockUntil =
    lockVisible && result.retryAt ? nextMinuteMs(result.retryAt) : undefined;
  const lockBlocks = lockVisible && hydrated && !lockElapsed;
  const wrong =
    result?.ok === false &&
    (result.reason === "wrong_code" ||
      (result.reason === undefined && result.code === "validation.failed"));
  const refusal = result?.ok === false ? refusalText(t, result) : undefined;
  const lockedMessage = lockVisible
    ? (result.retryAt &&
        formatLockedRetry(
          t,
          format,
          false,
          result.retryAt,
          "web.account.secondStep.locked",
        )) ||
      refusal ||
      t("web.account.security.code.locked")
    : undefined;

  useEffect(() => {
    if (!lockVisible || lockUntil === undefined || lockElapsed) return;
    let timer: number | undefined;
    const maxDelay = 2_147_483_647;
    const remaining = lockUntil - Date.now();
    if (remaining <= 0) {
      timer = window.setTimeout(() => {
        setElapsedFor(result);
      }, 0);
      return () => {
        window.clearTimeout(timer);
      };
    }
    const tick = () => {
      const left = lockUntil - Date.now();
      if (left > 0) {
        timer = window.setTimeout(tick, Math.min(left, maxDelay));
        return;
      }
      setExpiredFor(result);
    };
    timer = window.setTimeout(tick, Math.min(remaining, maxDelay));
    return () => {
      window.clearTimeout(timer);
    };
  }, [lockElapsed, lockUntil, lockVisible, result]);

  const screen = codes
    ? "codes"
    : setup
      ? "setup"
      : step === "setup"
        ? "start"
        : "verify";
  const root = useRef<HTMLDivElement>(null);
  const shown = useRef(screen);
  // The pressed button leaves with its view, so the next view's heading takes the focus.
  useLayoutEffect(() => {
    if (shown.current === screen) return;
    shown.current = screen;
    const heading = root.current?.querySelector("h1");
    if (!heading) return;
    heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
  }, [screen]);

  function controls(values: Record<string, string>) {
    return {
      action: formAction,
      onSubmit: (event: SubmitEvent<HTMLFormElement>) => {
        onSubmit(event);
        if (event.defaultPrevented) return;
        const code = new FormData(event.currentTarget).get("code");
        setSent(typeof code === "string" ? code : "");
      },
      hidden: <HiddenFields values={values} />,
    };
  }

  function view() {
    if (codes)
      return (
        <LanguageSlotContext.Provider value={null}>
          <SaveBackupCodesView
            codes={codes}
            copyable={hydrated}
            nextHref={nextHref}
          />
        </LanguageSlotContext.Provider>
      );

    if (setup) {
      const uri =
        URL.parse(setup.uri)?.protocol === "otpauth:" ? setup.uri : undefined;
      return (
        <AuthenticatorSetupView
          recovery
          phone={phone}
          setup={{
            key: setup.secret,
            qrPayload: uri,
            authenticatorHref: uri,
            codeRule: codeRules?.authenticator,
            codeFormat: codeRules?.authenticatorFormat,
            qrOpen,
            verification:
              lockVisible && !pending
                ? {
                    status: lockBlocks ? "locked" : "wrong",
                    value: sent,
                    message: lockedMessage,
                  }
                : wrong && !pending
                  ? { status: "wrong", value: sent, message: refusal }
                  : undefined,
          }}
          busy={pending}
          notice={wrong || lockVisible ? undefined : refusalNotice(result)}
          controls={controls({ intent: "finish" })}
          backHref={backHref}
          onQrOpenChange={setQrOpen}
          onClose={() => {}}
          onVerify={() => {}}
        />
      );
    }

    if (step === "setup")
      return (
        <SetUpAgainView
          busy={pending}
          notice={
            lockVisible
              ? { tone: "warning", message: lockedMessage }
              : lockExpired
                ? undefined
                : refusalNotice(result)
          }
          controls={controls({ intent: "start" })}
          backHref={backHref}
        />
      );

    return (
      <SecondStepView
        key={method}
        verification={
          pending
            ? { kind: "checking" }
            : invalid
              ? { kind: "wrong", value: sent }
              : { kind: result?.ok === false ? "refused" : "ready" }
        }
        refusal={refusal}
        focusKey={result}
        codeRules={codeRules}
        authenticatorFormat={codeRules?.authenticatorFormat}
        initialMethod={method}
        controls={controls({ intent: "verify", method })}
        methodHref={methodHref}
        backHref={backHref}
        onVerify={() => {}}
        onEdit={() => {}}
        onRetry={() => {
          window.location.reload();
        }}
      />
    );
  }

  return (
    <SignOutGuard state={signOut}>
      <div ref={root}>
        <DocumentContinuation
          href={value?.kind === "document" ? value.href : undefined}
        />
        {view()}
      </div>
    </SignOutGuard>
  );
}
