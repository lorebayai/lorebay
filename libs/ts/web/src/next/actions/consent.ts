"use server";

import { z } from "zod";

import { createSignIn } from "../../api/accounts";
import { call, newIdempotencyKey } from "../../server/caller";
import { endSessionOnRefusal } from "../../server/session";
import {
  authAccess,
  documentAddress,
  formFields,
  refused,
  type AuthState,
} from "../auth/auth-action";

export type ConsentResult = AuthState<
  | { kind: "document"; href: string }
  | { kind: "connected" | "canceled" }
  | { kind: "review"; namespace: string }
> & { namespace?: string };

type ConsentDecision = {
  request: z.input<typeof createSignIn.input.shape.request>;
  namespaces: readonly string[];
  agent?: string;
  name?: string;
  choosePosts: boolean;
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
  if (!(await authAccess(route, true)))
    return { ok: false, code: "unavailable" };
  const review = z
    .object({
      intent: z.literal("review_namespace"),
      namespace: z.string().min(1),
    })
    .safeParse(formFields(form, ["intent", "namespace"]));
  if (review.success && options.namespaces.includes(review.data.namespace))
    return {
      ok: true,
      value: { kind: "review", namespace: review.data.namespace },
    };
  const reviewed =
    previous?.ok && previous.value.kind === "review"
      ? previous.value.namespace
      : previous?.namespace;
  const selected = decisionInput.safeParse(
    formFields(form, ["decision", "namespace", "posting"]),
  );
  if (!selected.success) return { ok: false, code: "validation.failed" };
  const { decision, posting } = selected.data;
  const namespace =
    selected.data.namespace ||
    reviewed ||
    (options.namespaces.length === 1 || decision === "cancel"
      ? options.namespaces[0]
      : undefined);
  if (!namespace || !options.namespaces.includes(namespace))
    return {
      ok: false,
      code: "validation.failed",
      detail: "Choose a namespace.",
    };
  if (decision === "connect" && options.choosePosts && !posting)
    return {
      ok: false,
      code: "validation.failed",
      detail: "Choose where this tool posts.",
      namespace,
    };

  const input = createSignIn.input.safeParse({
    decision,
    namespace,
    request: options.request,
    agent: options.agent,
    name: options.name,
    posts:
      options.choosePosts && posting !== undefined && decision === "connect"
        ? posting === "shared"
        : undefined,
  });
  if (!input.success) return { ok: false, code: "validation.failed" };

  try {
    const result = await call(createSignIn, input.data, {
      idempotencyKey: newIdempotencyKey(),
    });
    if (result.redirect) {
      const href = documentAddress(result.redirect, true);
      return href
        ? { ok: true, value: { kind: "document", href } }
        : { ok: false, code: "unavailable" };
    }
    if (typeof options.request !== "string")
      return { ok: false, code: "unavailable", namespace };
    return {
      ok: true,
      value: { kind: decision === "connect" ? "connected" : "canceled" },
    };
  } catch (error) {
    endSessionOnRefusal(error, address);
    return { ...refused(error), namespace };
  }
}
