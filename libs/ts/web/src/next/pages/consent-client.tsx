"use client";

import { isRedirectError } from "next/dist/client/components/redirect-error";
import { useId, useState } from "react";

import { ServerAway } from "../../shell/offline-retry";
import {
  announceSignOut,
  signOutTarget,
  useSignOutRedirect,
} from "../../shell/sign-out-signal";
import { OfflineNotice } from "../../shell/state-view";

import {
  ConsentView,
  type ConsentPostDestination,
  type ConsentRequest,
  type ConsentTool,
} from "../../views/agents/joining/consent-view";
import type { OrgOption } from "../../views/agents/joining/org-pick";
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
  if (signOut.hidden)
    return signOut.offline ? (
      <ServerAway value={signOut.offline === "away"}>
        <OfflineNotice onRetry={signOut.retry} />
      </ServerAway>
    ) : null;
  return (
    <ConsentView
      state="wrong_account"
      message={message}
      action={hydrated ? wrapSwitchAccount(basePath, action) : action}
    />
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
  const id = useId();
  const hydrated = useHydrated();
  const { basePath } = signOutTarget(webBase);
  const signOut = useSignOutRedirect(webBase, { reader, returnPath });
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action);
  const [chosenNamespace, setNamespace] = useState<string>();
  const initialNamespace =
    namespaces.length === 1 ? (namespaces[0]?.id ?? "") : "";
  const [posting, setPosting] = useState<ConsentPostDestination>(
    () => result?.draft?.posting ?? "private",
  );
  if (signOut.hidden)
    return signOut.offline ? (
      <ServerAway value={signOut.offline === "away"}>
        <OfflineNotice onRetry={signOut.retry} />
      </ServerAway>
    ) : null;
  const outcome = result?.ok ? result.value : undefined;
  const reviewedNamespace =
    outcome?.kind === "review" ? outcome.namespace : result?.namespace;
  const namespace = chosenNamespace ?? reviewedNamespace ?? initialNamespace;
  const org = namespaces.find(({ id: candidate }) => candidate === namespace);
  const draftNamespace = namespaces.find(
    ({ id: candidate }) => candidate === result?.draft?.namespace,
  )?.id;
  const reviewing =
    namespaces.length > 1 &&
    (!hydrated ||
      (chosenNamespace === undefined &&
        draftNamespace !== undefined &&
        draftNamespace !== namespace));
  if (outcome?.kind === "connected" || outcome?.kind === "canceled")
    return (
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
  if (result?.ok === false && result.code === "not_found.generic")
    return <ConsentView state="lapsed" />;
  if (
    result?.ok === false &&
    result.code === "sign_in.wrong_account" &&
    result.detail
  )
    return (
      <ConsentView
        state="wrong_account"
        message={result.detail}
        action={
          hydrated ? wrapSwitchAccount(basePath, switchAccount) : switchAccount
        }
      />
    );
  if (result?.ok === false && result.refusal)
    return <ConsentView state="refused" {...result.refusal} />;

  const choices = {
    options: namespaces.map((option) => ({
      ...option,
      letter: option.initial,
    })),
    value: reviewing ? (draftNamespace ?? namespace) : namespace,
    onChange: setNamespace,
    review: reviewing,
  };
  return (
    <ConsentView
      state="prompt"
      tool={tool}
      request={request}
      org={org}
      namespacePick={namespaces.length > 1 ? choices : undefined}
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
          ? (result.detail ?? "We couldn’t make that decision. Try again.")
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
              namespace: namespace || undefined,
              posting: hydrated ? posting : undefined,
            }}
          />
        ),
        native: !hydrated,
      }}
    />
  );
}
