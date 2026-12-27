"use server";

import { z } from "zod";

import { createSignIn } from "../../api/accounts";
import { call, newIdempotencyKey, WebApiError } from "../../server/caller";
import { endSessionOnRefusal } from "../../server/session";
import { appRefusal, type AppRefusal } from "../auth/app-refusal";
import {
  authAccess,
  documentAddress,
  formFields,
  readAuthPreamble,
  refused,
  type AuthState,
} from "../auth/auth-action";

export type ConsentResult = AuthState<
  | { kind: "connected" | "canceled"; href?: string }
  | { kind: "review"; namespace: string },
  { namespace?: string; posting?: "shared" | "private" }
> & { namespace?: string; refusal?: AppRefusal };

type ConsentDecision = {
  request: z.input<typeof createSignIn.input.shape.request>;
  namespaces: readonly string[];
  agent?: string;
  name?: string;
  choosePosts: boolean;
  /** The posting answer a first sign-in showed as the tool's own. */
  declaredPosts?: boolean;
};

const decisionInput = z.object({
  decision: createSignIn.input.shape.decision,
  namespace: z.string().optional(),
  posting: z.enum(["shared", "private"]).optional(),
});

export async function consentAction(
  options: ConsentDecision,
  address: string,
  previous: ConsentResult | null,
  form: FormData,
): Promise<ConsentResult> {
  const route =
    typeof options.request === "string" ? "consent_link" : "consent";
  const rawIntent = formFields(form, ["intent", "namespace"]);
  const review = z
    .object({
      intent: z.literal("review_namespace"),
      namespace: z.string().min(1),
    })
    .safeParse(rawIntent);
  const reviewed =
    previous?.ok && previous.value.kind === "review"
      ? previous.value.namespace
      : previous?.namespace;
  const selected = decisionInput.safeParse(
    formFields(form, ["decision", "namespace", "posting"]),
  );
  if (!(await readAuthPreamble(() => authAccess(route, true)))) {
    const namespace = review.data?.namespace ?? selected.data?.namespace;
    return {
      ok: false,
      code: "unavailable",
      namespace:
        reviewed && options.namespaces.includes(reviewed)
          ? reviewed
          : undefined,
      draft: {
        namespace:
          namespace && options.namespaces.includes(namespace)
            ? namespace
            : undefined,
        posting: options.choosePosts ? selected.data?.posting : undefined,
      },
    };
  }
  if (rawIntent.intent === "review_namespace") {
    if (review.success && options.namespaces.includes(review.data.namespace))
      return {
        ok: true,
        value: { kind: "review", namespace: review.data.namespace },
      };
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.accountAccess.consent.chooseNamespace",
      draft: {
        posting: options.choosePosts ? selected.data?.posting : undefined,
      },
    };
  }
  if (!selected.success) return { ok: false, code: "validation.failed" };
  const { decision, posting } = selected.data;
  // A refusal without script redraws the page, which must not fall back from "shared" to the preselected answer.
  const draft = { posting: options.choosePosts ? posting : undefined };
  const namespace =
    selected.data.namespace ||
    reviewed ||
    (options.namespaces.length === 1 ? options.namespaces[0] : undefined);
  const targetNamespace =
    namespace || (decision === "cancel" ? options.namespaces[0] : undefined);
  if (!targetNamespace || !options.namespaces.includes(targetNamespace))
    return {
      ok: false,
      code: "validation.failed",
      messageKey: "web.accountAccess.consent.chooseNamespace",
      draft,
    };
  const picked =
    options.choosePosts && posting !== undefined
      ? posting === "shared"
      : undefined;
  const input = createSignIn.input.safeParse({
    decision,
    namespace: targetNamespace,
    request: options.request,
    agent: options.agent,
    name: options.name,
    // A tool can change its declaration while the page is open; the server refuses a stale answer.
    posts:
      decision === "connect" ? (options.declaredPosts ?? picked) : undefined,
  });
  if (!input.success) return { ok: false, code: "validation.failed", draft };

  try {
    const result = await call(createSignIn, input.data, {
      idempotencyKey: newIdempotencyKey(),
    });
    const kind = decision === "connect" ? "connected" : "canceled";
    if (result.redirect) {
      const href = documentAddress(result.redirect, true);
      return href
        ? { ok: true, value: { kind, href }, namespace }
        : { ok: false, code: "unavailable", draft };
    }
    if (typeof options.request !== "string")
      return { ok: false, code: "unavailable", namespace, draft };
    return { ok: true, value: { kind }, namespace };
  } catch (error) {
    endSessionOnRefusal(error, address);
    const refusal =
      error instanceof WebApiError ? appRefusal(error) : undefined;
    return { ...refused(error), namespace, draft, refusal };
  }
}
