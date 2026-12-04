"use client";

import { useId, useState } from "react";
import { Button } from "@lorebay/ui/button";

import { consentWords } from "../../tables/consent";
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

type Namespace = Omit<OrgOption, "letter"> & { initial: string };

export function ConsentClient({
  request,
  tool,
  namespaces,
  readOnly,
  declaredPosting,
  action,
}: {
  request: ConsentRequest;
  tool: ConsentTool;
  namespaces: readonly Namespace[];
  readOnly: boolean;
  declaredPosting?: ConsentPostDestination;
  action: (
    previous: ConsentResult | null,
    form: FormData,
  ) => Promise<ConsentResult>;
}) {
  const id = useId();
  const hydrated = useHydrated();
  const { result, formAction, pending, onSubmit } = useAuthSubmission(action);
  const [chosenNamespace, setNamespace] = useState<string>();
  const initialNamespace =
    namespaces.length === 1 ? (namespaces[0]?.id ?? "") : "";
  const [posting, setPosting] = useState<ConsentPostDestination | null>(
    () => result?.draft?.posting ?? null,
  );
  const outcome = result?.ok ? result.value : undefined;
  const reviewedNamespace =
    outcome?.kind === "review" ? outcome.namespace : result?.namespace;
  const namespace = chosenNamespace ?? reviewedNamespace ?? initialNamespace;
  const org = namespaces.find(({ id: candidate }) => candidate === namespace);
  const draftNamespace = namespaces.find(
    ({ id: candidate }) => candidate === result?.draft?.namespace,
  )?.id;
  const useReviewPicker =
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
          continueHref={outcome.href}
        />
      </>
    );
  if (result?.ok === false && result.code === "not_found.generic")
    return <ConsentView state="lapsed" />;

  const choices = {
    options: namespaces.map((option) => ({
      ...option,
      letter: option.initial,
    })),
    value: namespace,
    onChange: setNamespace,
  };
  const words = consentWords.prompt;
  const picker = useReviewPicker && (
    <form action={formAction} onSubmit={onSubmit}>
      <input type="hidden" name="intent" value="review_namespace" />
      <label>
        {words.namespace}{" "}
        <select
          name="namespace"
          defaultValue={draftNamespace ?? namespace}
          required
        >
          <option value="">Choose a namespace</option>
          {namespaces.map(({ id, name }) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
      </label>
      <Button type="submit" size="page-action">
        Review permissions
      </Button>
    </form>
  );
  const fields = (
    <>
      <HiddenFields
        values={{
          namespace: namespace || undefined,
          posting: hydrated ? (posting ?? undefined) : undefined,
        }}
      />
      {!hydrated && !declaredPosting && org && (
        <fieldset>
          <legend>{words.wherePosts}</legend>
          <label>
            <input
              type="radio"
              name="posting"
              value="private"
              defaultChecked={posting === "private"}
            />{" "}
            {words.private}
          </label>
          <label>
            <input
              type="radio"
              name="posting"
              value="shared"
              defaultChecked={posting === "shared"}
            />{" "}
            {words.shared}
          </label>
        </fieldset>
      )}
    </>
  );
  return (
    <ConsentView
      state="prompt"
      tool={tool}
      request={request}
      org={org}
      namespacePick={
        namespaces.length > 1 && !useReviewPicker ? choices : undefined
      }
      readOnly={readOnly}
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
        fields,
        nativePick: picker || undefined,
        native: !hydrated,
      }}
    />
  );
}
