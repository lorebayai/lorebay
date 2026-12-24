import "server-only";

import { headers } from "next/headers";
import { cache } from "react";
import { z } from "zod";

import { getSetupLink } from "../api/accounts";
import { capabilitiesSchema, type Discovery } from "../api/discovery";
import { isReleased, releasedSurfaces } from "../capabilities";
import { routes } from "../routes";
import { setupLinkRefusal } from "../views/account/accounts/setup-link/setup-link-state";
import type { SetupLinkRefusal } from "../views/account/accounts/setup-link/setup-link-view";
import { WebApiError } from "./caller";

const route = z.enum(["sign_in", "sign_up", "setup_link", "forgot_password"]);
export type AccountDocumentRoute = z.output<typeof route>;

const mode = z.enum(["run", "hosted"]).nullable();
const authDiscovery = z.object({
  surfaces: z.array(z.string()),
  capabilities: capabilitiesSchema
    .pick({ sign_up: true, bot_check: true })
    .extend({
      sign_in_methods: capabilitiesSchema.shape.sign_in_methods.pick({
        password: true,
        email_link: true,
        oidc: true,
      }),
      flow_modes: z.object({
        sign_up: mode,
        recovery: mode,
        session_token: mode,
      }),
    }),
});
export type AccountDiscovery = z.output<typeof authDiscovery>;

type SetupLink =
  | { kind: "account" }
  | { kind: "namespace"; org: string; namesAddress: boolean }
  | { kind: SetupLinkRefusal["state"]; sentence?: string };

type AccountDocument = {
  route: AccountDocumentRoute;
  discovery: AccountDiscovery;
  challenge: boolean;
  setup?: SetupLink;
};

const context = {
  route: "x-lorebay-auth-document",
  released: "x-lorebay-auth-released",
  signup: "x-lorebay-auth-signup",
  signupMode: "x-lorebay-auth-signup-mode",
  recoveryMode: "x-lorebay-auth-recovery-mode",
  sessionMode: "x-lorebay-auth-session-mode",
  password: "x-lorebay-auth-password",
  emailLink: "x-lorebay-auth-email-link",
  oidc: "x-lorebay-auth-oidc",
  checkProvider: "x-lorebay-auth-check-provider",
  checkKey: "x-lorebay-auth-check-key",
  challenge: "x-lorebay-auth-challenge",
  setup: "x-lorebay-auth-setup",
  setupOrg: "x-lorebay-auth-setup-org",
  setupAddress: "x-lorebay-auth-setup-address",
  setupSentence: "x-lorebay-auth-setup-sentence",
} as const;

export const accountDocumentHeaders = Object.values(context);

export function accountDocumentRoute(id: string | undefined) {
  const match = route.safeParse(id);
  return match.success ? match.data : undefined;
}

export function projectAccountDiscovery(
  discovery: Discovery,
): AccountDiscovery {
  return authDiscovery.parse({
    surfaces: [...releasedSurfaces(discovery)],
    capabilities: discovery.capabilities,
  });
}

const setupCode = getSetupLink.input.shape.code
  .min(1)
  .refine((value) => value.trim() !== "");

export function readSetupCode(query: URLSearchParams) {
  const values = query.getAll("code");
  const parsed = setupCode.safeParse(
    values.length === 1 ? values[0] : undefined,
  );
  return parsed.success ? parsed.data : undefined;
}

export function projectSetupLink(
  link: z.output<typeof getSetupLink.answer>,
): SetupLink {
  if (link.name !== undefined || link.username !== undefined)
    return { kind: "account" };
  return {
    kind: "namespace",
    org: link.tenant.name,
    namesAddress: link.names_address,
  };
}

export function refusedSetupLink(error: unknown): SetupLink | undefined {
  if (!(error instanceof WebApiError)) return;
  const refusal = setupLinkRefusal(error.code, error.detail);
  return refusal && { kind: refusal.state, sentence: refusal.sentence };
}

export function routeReleased(
  route: AccountDocumentRoute,
  discovery: AccountDiscovery,
) {
  return isReleased(routes[route].surface, releasedSurfaces(discovery));
}

function flag(value: boolean) {
  return value ? "1" : "0";
}

export function writeAccountDocument(
  headers: Headers,
  document: AccountDocument | "unavailable",
) {
  if (document === "unavailable") {
    headers.set(context.route, document);
    return;
  }
  const { discovery, setup } = document;
  const {
    sign_up: signup,
    flow_modes: modes,
    sign_in_methods: methods,
    bot_check: bot,
  } = discovery.capabilities;
  headers.set(context.route, document.route);
  headers.set(context.released, discovery.surfaces.join(" "));
  if (signup) headers.set(context.signup, signup);
  if (modes.sign_up) headers.set(context.signupMode, modes.sign_up);
  if (modes.recovery) headers.set(context.recoveryMode, modes.recovery);
  if (modes.session_token)
    headers.set(context.sessionMode, modes.session_token);
  headers.set(context.password, flag(methods.password));
  headers.set(context.emailLink, flag(methods.email_link));
  headers.set(
    context.oidc,
    new URLSearchParams(
      methods.oidc.map(({ id, name }) => [id, name]),
    ).toString(),
  );
  if (bot) {
    headers.set(context.checkProvider, encodeURIComponent(bot.provider));
    headers.set(context.checkKey, encodeURIComponent(bot.site_key));
  }
  headers.set(context.challenge, flag(document.challenge));
  if (setup) headers.set(context.setup, setup.kind);
  if (setup?.kind === "namespace") {
    headers.set(context.setupOrg, encodeURIComponent(setup.org));
    headers.set(context.setupAddress, flag(setup.namesAddress));
  }
  if (setup && "sentence" in setup && setup.sentence !== undefined)
    headers.set(context.setupSentence, encodeURIComponent(setup.sentence));
}

const readFlag = z.enum(["0", "1"]).transform((value) => value === "1");

export const readAccountDocument = cache(
  async (): Promise<AccountDocument | undefined> => {
    const incoming = await headers();
    const id = incoming.get(context.route);
    if (id === null) return;
    // Retrying through this document could render a challenge without its CSP grant.
    if (id === "unavailable")
      throw new WebApiError(0, "server.unreachable", "unreachable");
    const provider = incoming.get(context.checkProvider);
    const siteKey = incoming.get(context.checkKey);
    const discovery = authDiscovery.parse({
      surfaces: (incoming.get(context.released) ?? "")
        .split(" ")
        .filter(Boolean),
      capabilities: {
        sign_up: incoming.get(context.signup),
        flow_modes: {
          sign_up: incoming.get(context.signupMode),
          recovery: incoming.get(context.recoveryMode),
          session_token: incoming.get(context.sessionMode),
        },
        sign_in_methods: {
          password: readFlag.parse(incoming.get(context.password)),
          email_link: readFlag.parse(incoming.get(context.emailLink)),
          oidc: Array.from(
            new URLSearchParams(incoming.get(context.oidc) ?? ""),
            ([id, name]) => ({ id, name }),
          ),
        },
        bot_check:
          provider === null && siteKey === null
            ? null
            : {
                provider: decodeURIComponent(z.string().parse(provider)),
                site_key: decodeURIComponent(z.string().parse(siteKey)),
              },
      },
    });
    const challenge = readFlag.parse(incoming.get(context.challenge));
    const setupKind = z
      .enum([
        "account",
        "namespace",
        "ended",
        "not_offered",
        "personal_namespace",
      ])
      .nullable()
      .parse(incoming.get(context.setup));
    let setup: SetupLink | undefined;
    if (setupKind === "namespace")
      setup = {
        kind: setupKind,
        org: decodeURIComponent(
          z.string().parse(incoming.get(context.setupOrg)),
        ),
        namesAddress: readFlag.parse(incoming.get(context.setupAddress)),
      };
    else if (setupKind === "account") setup = { kind: setupKind };
    else if (setupKind !== null) {
      const sentence = incoming.get(context.setupSentence);
      setup = {
        kind: setupKind,
        sentence: sentence === null ? undefined : decodeURIComponent(sentence),
      };
    }
    return { route: route.parse(id), discovery, challenge, setup };
  },
);
