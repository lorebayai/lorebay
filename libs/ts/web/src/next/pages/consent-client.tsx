"use client";

import { useTranslations } from "#translator";
import { isRedirectError } from "next/dist/client/components/redirect-error";
import { useId, useState } from "react";

import { refusalText } from "../../shell/action-result";
import { SignOutGuard } from "../../shell/sign-out-guard";
import {
  announceSignOut,
  signOutTarget,
  useSignOutRedirect,
} from "../../shell/sign-out-signal";

import { consentStopState } from "../../tables/consent";
import {
  ConsentView,
  type ConsentPostDestination,
  type ConsentRequest,
  type ConsentTool,
  type OrgOption,
} from "../../views/agents/joining/consent-view";
import type { ConsentResult } from "../actions/consent";
import {
  DocumentContinuation,
  HiddenFields,
  useHydrated,
} from "../auth/auth-forms";
import { useAuthSubmission } from "../auth/use-auth-submission";

type Namespace = Omit<OrgOption, "letter"> & {
  initial: string;
  readOnly: boolean;
};

function wrapSwitchAccount(
  basePath: string,
  action: (form: FormData) => Promise<void>,
) {
  return async (form: FormData) => {
    try {
      await action(form);
    } catch (error) {
      if (isRedirectError(error)) announceSignOut(basePath);
      throw error;
    }
  };
}

export function ConsentWrongAccount({
  webBase,
  reader,
  returnPath,
  message,
  action,
}: {
  webBase: string;
  reader: string;
  returnPath: string;
  message: string;
  action: (form: FormData) => Promise<void>;
}) {
  const hydrated = useHydrated();
  const { basePath } = signOutTarget(webBase);
  const signOut = useSignOutRedirect(webBase, { reader, returnPath });
  return (
    <SignOutGuard state={signOut}>
      <ConsentView
        state="wrong_account"
        message={message}
        action={hydrated ? wrapSwitchAccount(basePath, action) : action}
      />
    </SignOutGuard>
  );
}

export function ConsentClient({
  webBase,
  reader,
  returnPath,
  request,
  tool,
  namespaces,
  declaredPosting,
  myAgents,
  action,
  switchAccount,
}: {
  webBase: string;
  reader: string;
  returnPath: string;
  request: ConsentRequest;
  tool: ConsentTool;
  namespaces: readonly Namespace[];
  declaredPosting?: ConsentPostDestination;
  myAgents: boolean;
  switchAccount: (form: FormData) => Promise<void>;
  action: (
    previous: ConsentResult | null,
    form: FormData,
  ) => Promise<ConsentResult>;
}) {
  const t = useTranslations();
  const id = useId();
  const hydrated = useHydrated();
  const { basePath } = signOutTarget(webBase);
  const signOut = useSignOutRedirect(webBase, { reader, returnPath });
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action);
  const [chosenNamespace, setNamespace] = useState<string>();
  const [confirmedNamespace, setConfirmedNamespace] = useState<
    string | null | undefined
  >(undefined);
  const hasChoices = namespaces.length > 1;
  const initialNamespace =
    namespaces.length === 1 ? (namespaces[0]?.id ?? "") : "";
  const [posting, setPosting] = useState<ConsentPostDestination>(
    () => result?.draft?.posting ?? "private",
  );
  const outcome = result?.ok ? result.value : undefined;
  const reviewedNamespace =
    outcome?.kind === "review" ? outcome.namespace : result?.namespace;
  const draftNamespace = namespaces.find(
    ({ id: candidate }) => candidate === result?.draft?.namespace,
  )?.id;
  const selectedNamespace =
    chosenNamespace ?? reviewedNamespace ?? draftNamespace ?? initialNamespace;
  const selectedOrg = namespaces.find(
    ({ id: candidate }) => candidate === selectedNamespace,
  );
  const confirmed = hydrated
    ? confirmedNamespace === undefined
      ? reviewedNamespace
      : (confirmedNamespace ?? undefined)
    : reviewedNamespace;
  const org = hasChoices
    ? namespaces.find(({ id: candidate }) => candidate === confirmed)
    : selectedOrg;
  const reviewing = hasChoices && !org;
  const choices = {
    options: namespaces.map((option) => ({
      ...option,
      letter: option.initial,
    })),
    value: selectedNamespace,
    onChange: setNamespace,
    onContinue: () => {
      if (selectedOrg) setConfirmedNamespace(selectedOrg.id);
    },
    review: reviewing,
  };
  let body;
  const stopped =
    result?.ok === false ? consentStopState(result.code, true) : undefined;
  if (outcome?.kind === "connected" || outcome?.kind === "canceled")
    body = (
      <>
        <DocumentContinuation href={outcome.href} showFallback={false} />
        <ConsentView
          state={outcome.kind}
          tool={tool.name}
          request={request}
          org={org?.name}
          continueHref={outcome.href}
        />
      </>
    );
  else if (stopped) body = <ConsentView state={stopped} />;
  else if (
    result?.ok === false &&
    result.code === "sign_in.wrong_account" &&
    result.detail
  )
    body = (
      <ConsentView
        state="wrong_account"
        message={result.detail}
        action={
          hydrated ? wrapSwitchAccount(basePath, switchAccount) : switchAccount
        }
      />
    );
  else if (result?.ok === false && result.refusal)
    body = <ConsentView state="refused" {...result.refusal} />;
  else
    body = (
      <ConsentView
        state="prompt"
        tool={tool}
        request={request}
        org={reviewing ? undefined : org}
        namespacePick={reviewing ? choices : undefined}
        onChangeNamespace={
          hasChoices && hydrated && !reviewing
            ? () => {
                if (org) setNamespace(org.id);
                setConfirmedNamespace(null);
              }
            : undefined
        }
        changeNamespaceHref={hasChoices && !hydrated ? returnPath : undefined}
        readOnly={org?.readOnly}
        myAgents={myAgents}
        posting={
          declaredPosting
            ? { kind: "declared", value: declaredPosting }
            : { kind: "choose", value: posting, onChange: setPosting }
        }
        busy={pending}
        refusal={
          result?.ok === false
            ? (refusalText(t, result) ??
              `${t("web.accountAccess.consent.decisionFailed")} ${t("web.accountAccess.consent.tryAgain")}`)
            : undefined
        }
        onConfirm={() => {}}
        onCancel={() => {}}
        form={{
          id,
          action: formAction,
          onSubmit,
          fields: (
            <HiddenFields
              values={{
                namespace: reviewing ? undefined : org?.id,
                posting: hydrated ? posting : undefined,
              }}
            />
          ),
          native: !hydrated,
        }}
      />
    );
  return <SignOutGuard state={signOut}>{body}</SignOutGuard>;
}
