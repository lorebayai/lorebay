"use client";

import { useState } from "react";

import {
  CliCodeLapsedView,
  CliCodeView,
  CliSignInView,
  CliSignedInView,
  type CliNamespace,
} from "../../views/account/accounts/sign-in/cli-sign-in-view";
import { AccountFocused } from "../../views/account/accounts/sign-up/account-parts";
import type { CliCodeResult } from "../actions/cli-code";
import { HiddenFields, useHydrated } from "../auth/auth-forms";
import { useAuthSubmission, useStripCode } from "../auth/use-auth-submission";

type Request = {
  code: string;
  device: string;
  email?: string;
  expires: string;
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

export function CliCodeClient(props: Request | { entryHref: string }) {
  return "entryHref" in props ? (
    <CliCodeView getHref={props.entryHref} onSubmit={() => {}} />
  ) : (
    <CliDecision {...props} />
  );
}

function CliDecision({
  code,
  device,
  email,
  expires,
  namespaces,
  action,
}: Request) {
  const hydrated = useHydrated();
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action, {
    stripCode: true,
  });
  const [namespace, setNamespace] = useState(
    () =>
      namespaces.find(({ id }) => id === result?.draft?.namespace)?.id ??
      (namespaces.length === 1 ? (namespaces[0]?.id ?? "") : ""),
  );
  if (result?.ok)
    return result.value === "confirm" ? (
      <CliSignedInView device={device} />
    ) : (
      <AccountFocused
        title="The Lorebay CLI is not signed in"
        titleSize="section"
      />
    );
  if (result?.code === "not_found.generic") return <CliCodeLapsedView />;
  const nativeChoice = !hydrated && namespaces.length > 1 && (
    <label>
      Works in{" "}
      <select name="namespace" defaultValue={namespace}>
        <option value="">Choose a namespace</option>
        {namespaces.map(({ id, name }) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </select>
    </label>
  );
  return (
    <CliSignInView
      code={code}
      device={device}
      email={email}
      expires={
        new Intl.DateTimeFormat("en", {
          timeStyle: "short",
          timeZone: "UTC",
        }).format(new Date(expires)) + " UTC"
      }
      namespace={namespace}
      namespaces={namespaces}
      busy={pending}
      refusal={
        result
          ? (result.detail ?? "We couldn’t make that decision. Try again.")
          : undefined
      }
      controls={{
        action: formAction,
        onSubmit,
        hidden: !nativeChoice && (
          <HiddenFields values={{ namespace: namespace || undefined }} />
        ),
      }}
      nativeChoice={nativeChoice || undefined}
      onNamespaceChange={setNamespace}
      onConfirm={() => {}}
      onCancel={() => {}}
    />
  );
}
