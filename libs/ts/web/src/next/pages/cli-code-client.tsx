"use client";

import { useState } from "react";

import { SignOutGuard } from "../../shell/sign-out-guard";
import { useSignOutRedirect } from "../../shell/sign-out-signal";
import {
  CliCodeLapsedView,
  CliCodeView,
  CliNotSignedInView,
  CliSignInView,
  CliSignedInView,
  type CliNamespace,
  type CliStep,
} from "../../views/account/accounts/sign-in/cli-sign-in-view";
import { signInNotice } from "../../views/account/accounts/sign-in/sign-in-view";
import type { CliCodeResult } from "../actions/cli-code";
import { HiddenFields, useHydrated } from "../auth/auth-forms";
import { useAuthSubmission, useStripCode } from "../auth/use-auth-submission";

type Request = {
  webBase: string;
  reader: string;
  returnPath: string;
  code: string;
  device: string;
  email?: string;
  expires: string;
  step?: CliStep;
  namespaces: readonly CliNamespace[];
  action: (
    previous: CliCodeResult | null,
    form: FormData,
  ) => Promise<CliCodeResult>;
};

export function CliCodeLapsed() {
  useStripCode();
  return <CliCodeLapsedView />;
}

type Locked = { detail?: string; retryAt?: string };

const utcTime = (at: string | number) =>
  new Intl.DateTimeFormat("en", { timeStyle: "short", timeZone: "UTC" }).format(
    new Date(at),
  ) + " UTC";

const lockedNotice = ({ detail, retryAt }: Locked) =>
  retryAt
    ? signInNotice({
        kind: "locked",
        retryTime: utcTime(Math.ceil(Date.parse(retryAt) / 60_000) * 60_000),
      })
    : { tone: "warning" as const, message: detail };

export function CliCodeClient(
  props: Request | { entryHref: string; locked?: Locked },
) {
  useStripCode();
  return "entryHref" in props ? (
    <CliCodeView
      getHref={props.entryHref}
      notice={props.locked && lockedNotice(props.locked)}
      onSubmit={() => {}}
    />
  ) : (
    <CliDecision {...props} />
  );
}

function CliDecision({
  webBase,
  reader,
  returnPath,
  code,
  device,
  email,
  expires,
  namespaces,
  step,
  action,
}: Request) {
  const hydrated = useHydrated();
  const signOut = useSignOutRedirect(webBase, { reader, returnPath });
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action, {
    stripCode: true,
  });
  const [namespace, setNamespace] = useState(
    () =>
      namespaces.find(({ id }) => id === result?.draft?.namespace)?.id ??
      (namespaces.length === 1 ? (namespaces[0]?.id ?? "") : ""),
  );
  const native = !hydrated && namespaces.length > 1;
  const onConfirm = () => {};
  const confirmation = step ? { step, onConfirm } : { onConfirm };
  return (
    <SignOutGuard state={signOut}>
      {result?.ok ? (
        result.value === "confirm" ? (
          <CliSignedInView device={device} freshSignIn={step !== undefined} />
        ) : (
          <CliNotSignedInView step={step} />
        )
      ) : result?.code === "not_found.generic" ? (
        <CliCodeLapsedView />
      ) : (
        <CliSignInView
          {...confirmation}
          code={code}
          device={device}
          email={email}
          expires={utcTime(expires)}
          namespace={namespace}
          namespaces={namespaces}
          busy={pending}
          refusal={
            result?.code === "sign_in.locked"
              ? lockedNotice(result)
              : result
                ? (result.detail ??
                  "We couldn’t make that decision. Try again.")
                : undefined
          }
          controls={{
            action: formAction,
            onSubmit,
            hidden: !step && !native && (
              <HiddenFields values={{ namespace: namespace || undefined }} />
            ),
          }}
          native={native}
          onNamespaceChange={setNamespace}
          onCancel={() => {}}
        />
      )}
    </SignOutGuard>
  );
}
