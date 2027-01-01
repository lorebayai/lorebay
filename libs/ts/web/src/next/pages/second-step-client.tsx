"use client";

import { useLocale, useTranslations } from "#translator";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type SubmitEvent,
} from "react";

import { isDroppedConnection, refusalText } from "../../shell/action-result";
import { SignOutGuard } from "../../shell/sign-out-guard";
import { useSignOutRedirect } from "../../shell/sign-out-signal";
import { LanguageSlotContext } from "../../views/account/accounts/language-slot";
import { AuthenticatorSetupView } from "../../views/account/accounts/sign-in-and-security/security-dialogs";
import {
  SaveBackupCodesView,
  SecondStepView,
  SetUpAgainView,
} from "../../views/account/accounts/sign-in/second-step-view";
import { useSecondStepLock } from "../../views/account/accounts/use-second-step-lock";
import type { SecondStepResult } from "../actions/second-step";
import {
  DocumentContinuation,
  HiddenFields,
  refusalNotice,
  useHydrated,
} from "../auth/auth-forms";
import { useAuthSubmission } from "../auth/use-auth-submission";
import {
  formatSecondStepRetry,
  useSecondStepClock,
} from "./use-second-step-clock";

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
  const { format, hasTimeZone } = useSecondStepClock(useLocale());
  const hydrated = useHydrated();
  const { result, formAction, pending, onSubmit } = useAuthSubmission(
    hydrated ? (previous, form) => runHydrated(action, previous, form) : action,
  );
  const phone = useSyncExternalStore(
    subscribePhone,
    () => matchMedia(phoneMedia).matches,
    () => false,
  );
  const [sent, setSent] = useState("");
  const [expiredFor, setExpiredFor] = useState<SecondStepResult | null>(null);
  const startForm = useRef<HTMLFormElement>(null);
  const started = useRef(false);
  const value = result?.ok ? result.value : undefined;
  const codes = value?.kind === "backup_codes" ? value.codes : undefined;
  const signOut = useSignOutRedirect(webBase, {
    returnPath,
    reader: codes ? userId : undefined,
  });
  const setup = value?.kind === "set_up" ? value : result?.setup;
  const failure =
    result?.ok === false && expiredFor !== result ? result : undefined;
  const locked =
    failure?.reason === "too_many_codes" || failure?.code === "sign_in.locked";
  const retryAt = locked ? failure.retryAt : undefined;
  const retryTime = formatSecondStepRetry(format, hasTimeZone, retryAt);
  const lockedMessage = retryTime
    ? t("web.account.secondStep.locked", { retryTime })
    : t("web.account.secondStep.lockedLater");
  const refusal = failure && refusalText(t, failure);

  useSecondStepLock(retryAt, failure, (expired) => {
    if (!expired || expired !== failure) return;
    setSent("");
    setExpiredFor(expired);
  });

  useEffect(() => {
    if (!hydrated || step !== "setup" || result || pending || started.current)
      return;
    started.current = true;
    startForm.current?.requestSubmit();
  }, [hydrated, step, result, pending]);

  const screen = codes
    ? "codes"
    : setup
      ? "setup"
      : step === "setup"
        ? "start"
        : locked
          ? "verify-lock"
          : "verify";
  const root = useRef<HTMLDivElement>(null);
  const shown = useRef(screen);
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
        if (hydrated && locked && values.intent === "start") {
          event.preventDefault();
          return;
        }
        onSubmit(event);
        if (event.defaultPrevented || values.intent !== "verify") return;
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
      const wrong = failure?.reason === "wrong_code";
      const message = locked
        ? lockedMessage
        : failure?.unanswered
          ? t("web.account.security.twoStep.unconfirmed")
          : (refusal ?? t("web.account.security.twoStep.failed"));
      return (
        <AuthenticatorSetupView
          recovery
          native={!hydrated}
          phone={phone}
          setup={{
            key: setup.secret,
            qrPayload: uri,
            authenticatorHref: uri,
            codeRule: codeRules?.authenticator,
            codeFormat: codeRules?.authenticatorFormat,
            backupCodesOffered: setup.backupCodesOffered,
            initialStep: failure ? "code" : undefined,
            verification: failure && {
              status: locked ? "locked" : wrong ? "wrong" : "other",
              retryAt,
              retryTime,
              message,
              attempt: failure,
            },
          }}
          busy={pending}
          controls={controls({ intent: "finish" })}
          backHref={backHref}
          onClose={() => {}}
          onVerify={() => {}}
        />
      );
    }

    if (step === "setup")
      return (
        <SetUpAgainView
          busy={pending}
          locked={hydrated && locked}
          notice={
            locked
              ? { tone: "warning", message: lockedMessage }
              : refusalNotice(failure ?? null)
          }
          controls={controls({ intent: "start" })}
          backHref={backHref}
          formRef={startForm}
        />
      );

    return (
      <SecondStepView
        key={method}
        verification={
          pending
            ? { kind: "checking" }
            : locked
              ? { kind: "locked", retryTime }
              : failure?.code === "validation.failed"
                ? { kind: "wrong", value: sent }
                : { kind: failure ? "refused" : "ready" }
        }
        refusal={refusal}
        focusKey={result}
        codeRules={codeRules}
        authenticatorFormat={
          hydrated ? codeRules?.authenticatorFormat : undefined
        }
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

async function runHydrated(
  action: Props["action"],
  previous: SecondStepResult | null,
  form: FormData,
): Promise<SecondStepResult> {
  try {
    return await action(previous, form);
  } catch (error) {
    if (!isDroppedConnection(error)) throw error;
    const setup =
      previous?.ok && previous.value.kind === "set_up"
        ? previous.value
        : previous?.setup;
    return {
      ok: false,
      code: "unavailable",
      setup,
      unanswered: form.get("intent") === "finish",
    };
  }
}
