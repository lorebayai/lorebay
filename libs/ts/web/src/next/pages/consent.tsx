import { host } from "@host";
import type { Translate } from "@lorebay/ui/messages";
import { redirect } from "next/navigation";
import { getTranslations } from "next-intl/server";
import type { z } from "zod";

import { createSignIn, getSignInRequest } from "../../api/accounts";
import { isReleased } from "../../capabilities";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { gate, withEndedNotice } from "../../server/gate";
import { endSessionOnRefusal } from "../../server/session";
import { namespaceName } from "../../shell/namespace-name";
import { oauthToolLabel } from "../../shell/oauth-tool-words";
import { consentStopState } from "../../tables/consent";
import {
  ConsentView,
  type ConsentRequest,
  type ConsentTool,
} from "../../views/agents/joining/consent-view";
import { consentAction } from "../actions/consent";
import { signOutAction } from "../actions/shell";
import { appRefusal } from "../auth/app-refusal";
import { documentAddress, signInAddress } from "../auth/auth-action";
import {
  AuthLinkNotice,
  authPageMetadata,
  authRequest,
  withAuthPageRetry,
} from "../auth/auth-page";
import { SignedOutLanguage } from "../auth/signed-out-language";
import { withAreas } from "../messages";
import { ConsentClient, ConsentWrongAccount } from "./consent-client";

export const generateMetadata = authPageMetadata("consent");

const authorization = createSignIn.input.shape.request.options[0];
type Authorization = z.output<typeof authorization>;
type SignInRequest = z.output<typeof getSignInRequest.answer>;

function readArguments(query: URLSearchParams): Authorization | undefined {
  const names = Object.keys(authorization.shape);
  if (names.some((name) => query.getAll(name).length > 1)) return undefined;
  const parsed = authorization.safeParse(Object.fromEntries(query));
  return parsed.success ? parsed.data : undefined;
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
  t: Translate,
): ConsentTool | undefined {
  const uri = tool.redirect_uri ? URL.parse(tool.redirect_uri) : null;
  if (tool.redirect_uri && !["https:", "http:"].includes(uri?.protocol ?? ""))
    return undefined;
  const host = uri?.hostname.replace(/\.+$/, "") ?? "";
  const local = /^((.*\.)?localhost|127(\.\d+){3}|\[::1\])$/.test(host);
  return {
    name: oauthToolLabel(tool, t),
    reportedName: tool.reported_name,
    mark: tool.vendor.code ?? undefined,
    verified: !tool.reported_name && tool.vendor.strength === "verified",
    strength: tool.reported_name ? "self_described" : tool.vendor.strength,
    returnsTo: uri
      ? local
        ? { kind: "computer" }
        : { kind: "web", domain: uri.port ? `${host}:${uri.port}` : host }
      : undefined,
    terms: safeTerms(data_terms, tool.vendor.name),
    documentHost: tool.document_host,
  };
}

const graphemeSegmenter = new Intl.Segmenter(undefined, {
  granularity: "grapheme",
});

function party(name: string) {
  const first =
    graphemeSegmenter.segment(name.trim())[Symbol.iterator]().next().value
      ?.segment ?? "";
  return {
    name,
    initial: first.toUpperCase(),
    tone: "tint-1" as const,
  };
}

function consentRequest(
  record: SignInRequest,
  t: Translate,
): ConsentRequest | undefined {
  const { person, sign_in: signIn, agent, name } = record;
  switch (record.kind) {
    case "first_sign_in":
      return { kind: "connect", person: person.name };
    case "second_sign_in":
      return agent
        ? {
            kind: "add-tool",
            person: person.name,
            agent: { ...party(agent.name), harness: agent.vendor?.name },
            connectedTool: signIn && oauthToolLabel(signIn, t),
            connectedToolReportedName: signIn?.reported_name,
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
  if (!request)
    return (
      <SignedOutLanguage show={!access.viewer}>
        <ConsentView state="lapsed" />
      </SignedOutLanguage>
    );
  const args = getSignInRequest.input.safeParse(
    typeof request === "string"
      ? { request }
      : { request: "authorize", ...request },
  );
  if (!args.success)
    return (
      <SignedOutLanguage show={!access.viewer}>
        <ConsentView state="lapsed" />
      </SignedOutLanguage>
    );
  if (!access.viewer)
    redirect((await withEndedNotice(signInAddress(path))).href);
  const switchAccount = signOutAction.bind(null, path);

  let record;
  try {
    record = await call(getSignInRequest, args.data);
  } catch (error) {
    endSessionOnRefusal(error, path);
    if (!(error instanceof WebApiError)) throw error;
    const stopped =
      error.code === "validation.failed"
        ? "lapsed"
        : consentStopState(error.code);
    if (stopped) return <ConsentView state={stopped} />;
    if (error.code === "sign_in.wrong_account" && error.detail)
      return (
        <ConsentWrongAccount
          webBase={host.bases.web}
          reader={access.viewer.userId}
          returnPath={path}
          message={error.detail}
          action={switchAccount}
        />
      );
    const refusal = appRefusal(error);
    if (refusal) return <ConsentView state="refused" {...refusal} />;
    throw error;
  }

  const t = await getTranslations();
  const prompt = consentRequest(record, t);
  const allowed = record.tenant
    ? [{ ...record.tenant, read_only: record.read_only }]
    : (record.namespaces ?? []);
  if (!prompt || allowed.length === 0) return <ConsentView state="lapsed" />;
  const tool = consentTool(record, t);
  if (!tool) return <ConsentView state="refused" cause="address" />;
  const choosePosts =
    record.kind === "first_sign_in" && record.posts_set_by !== "tool";
  const declaredPosts =
    record.kind === "first_sign_in" && !choosePosts ? record.posts : undefined;
  const mcpBase = host.bases.mcp
    .replace(/^https?:\/\//iu, "")
    .replace(/\/+$/u, "");
  return (
    <ConsentClient
      webBase={host.bases.web}
      reader={access.viewer.userId}
      returnPath={path}
      request={prompt}
      tool={tool}
      namespaces={allowed.map((org) => ({
        id: org.id,
        ...party(org.person_name ?? org.name),
        name: namespaceName(t, org),
        address: `${mcpBase}/${org.slug}`,
        readOnly: org.read_only,
      }))}
      myAgents={isReleased("my_agents", await readReleasedSurfaces())}
      switchAccount={switchAccount}
      declaredPosting={
        choosePosts ? undefined : record.posts ? "shared" : "private"
      }
      action={consentAction.bind(
        null,
        {
          request,
          namespaces: allowed.map(({ id }) => id),
          agent:
            record.kind === "second_sign_in" ? record.agent?.id : undefined,
          name: record.kind === "second_agent" ? record.name : undefined,
          choosePosts,
          declaredPosts,
        },
        path,
      )}
    />
  );
}

export const ConsentPageContent = withAuthPageRetry(consentPageContent);

function ConsentPage() {
  return <ConsentPageContent />;
}

export default withAreas(["account", "accountAccess", "agents"], ConsentPage);
