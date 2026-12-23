import { redirect } from "next/navigation";
import { z } from "zod";

import { createSignIn, getSignInRequest } from "../../api/accounts";
import { call, WebApiError } from "../../server/caller";
import { gate } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import {
  ConsentView,
  type ConsentRefusalCause,
  type ConsentRequest,
  type ConsentTool,
} from "../../views/agents/joining/consent-view";
import { consentAction } from "../actions/consent";
import { documentAddress, signInAddress } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authRequest,
  withAuthPageRetry,
} from "../auth/auth-page";
import { ConsentClient } from "./consent-client";

export { generateMetadata } from "../auth/auth-page";

const authorization = createSignIn.input.shape.request.options[0];
type Authorization = z.output<typeof authorization>;
type SignInRequest = z.output<typeof getSignInRequest.answer>;

function readArguments(query: URLSearchParams): Authorization | undefined {
  const names = Object.keys(authorization.shape);
  if (names.some((name) => query.getAll(name).length > 1)) return undefined;
  const parsed = authorization.safeParse(Object.fromEntries(query));
  return parsed.success ? parsed.data : undefined;
}

const causes = [
  "address",
  "client_id_mismatch",
  "invalid_document",
  "redirect_uri_not_listed",
  "response",
  "too_large",
  "unreachable",
] as const satisfies readonly ConsentRefusalCause[];
const refusalMembers = z.object({
  cause: z.enum(causes).catch("invalid_document"),
  host: z.string().optional().catch(undefined),
});

function appRefusal(error: WebApiError) {
  if (error.code === "sign_in.too_many_app_checks")
    return {
      cause: "limited" as const,
      retryMinutes: Math.ceil(Number(error.retryAfter) / 60) || undefined,
    };
  return error.code === "sign_in.app_refused"
    ? refusalMembers.parse(error.members ?? {})
    : undefined;
}

function safeTerms(
  terms: string | null | undefined,
  vendor: string,
): ConsentTool["terms"] {
  const href = terms && documentAddress(terms);
  return href ? { href, vendor } : undefined;
}

function consentTool(
  { tool, data_terms }: SignInRequest,
  request: Authorization | string,
): ConsentTool {
  const uri =
    typeof request === "string" ? null : URL.parse(request.redirect_uri);
  const local =
    uri &&
    (!["https:", "http:"].includes(uri.protocol) ||
      ["127.0.0.1", "[::1]", "localhost"].includes(uri.hostname));
  return {
    name: tool.name,
    mark: tool.vendor.code ?? undefined,
    verified: tool.vendor.strength === "verified",
    returnsTo: uri
      ? local
        ? { kind: "computer" }
        : { kind: "web", domain: uri.host }
      : undefined,
    terms: safeTerms(data_terms, tool.vendor.name),
    documentHost: tool.document_host,
  };
}

function party(name: string) {
  return {
    name,
    initial: Array.from(name.trim())[0]?.toLocaleUpperCase() ?? "",
    tone: "tint-1" as const,
  };
}

function consentRequest(record: SignInRequest): ConsentRequest | undefined {
  const { person, sign_in: signIn, agent, name } = record;
  switch (record.kind) {
    case "first_sign_in":
      return { kind: "connect", person: person.name };
    case "second_sign_in":
      return agent && signIn
        ? {
            kind: "add-tool",
            person: person.name,
            agent: party(agent.name),
            connectedTool: signIn.name,
          }
        : undefined;
    case "second_agent":
      return agent && name
        ? {
            kind: "add-agent",
            person: person.name,
            agent: party(name),
            connectedAgent: agent.name,
          }
        : undefined;
  }
}

async function consentPageContent({ token }: { token?: string }) {
  const access = await gate(token === undefined ? "consent" : "consent_link");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;
  const { path, url } = await authRequest();
  const request = token ?? readArguments(url.searchParams);
  if (!request) return <ConsentView state="lapsed" />;
  const args = getSignInRequest.input.safeParse(
    typeof request === "string"
      ? { request }
      : { request: "authorize", ...request },
  );
  if (!args.success) return <ConsentView state="lapsed" />;
  if (!access.viewer) redirect(signInAddress(path).href);

  let record;
  try {
    record = await call(getSignInRequest, args.data);
  } catch (error) {
    endSessionOnRefusal(error, path);
    if (!(error instanceof WebApiError)) throw error;
    if (error.code === "not_found.generic")
      return <ConsentView state="lapsed" />;
    const refusal = appRefusal(error);
    if (refusal) return <ConsentView state="refused" {...refusal} />;
    throw error;
  }

  const prompt = consentRequest(record);
  const allowed = record.tenant ? [record.tenant] : (record.namespaces ?? []);
  if (!prompt || allowed.length === 0) return <ConsentView state="lapsed" />;
  const choosePosts =
    record.kind === "first_sign_in" && record.posts_set_by !== "tool";
  return (
    <ConsentClient
      request={prompt}
      tool={consentTool(record, request)}
      namespaces={allowed.map(({ slug, name }) => ({
        id: slug,
        ...party(name),
      }))}
      readOnly={record.read_only}
      declaredPosting={
        choosePosts ? undefined : record.posts ? "shared" : "private"
      }
      action={consentAction.bind(
        null,
        {
          request,
          namespaces: allowed.map(({ slug }) => slug),
          agent:
            record.kind === "second_sign_in" ? record.agent?.id : undefined,
          name: record.kind === "second_agent" ? record.name : undefined,
          choosePosts,
        },
        path,
      )}
    />
  );
}

export const ConsentPageContent = withAuthPageRetry(consentPageContent);

export default function ConsentPage() {
  return <ConsentPageContent />;
}
