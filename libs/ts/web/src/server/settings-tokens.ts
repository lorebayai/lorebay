import "server-only";

import { host } from "@host";
import { getTranslations } from "next-intl/server";

import {
  listTokens,
  type TokenGrant,
  type TokenWireState,
} from "../api/accounts";
import { getNamespace } from "../api/namespaces";
import { isReleased } from "../capabilities";
import { emailSignInOnly } from "../next/auth/account-entry";
import { routePath } from "../routes";
import { namespaceName } from "../shell/namespace-name";
import { webAddress } from "./address";
import { call, WebApiError } from "./caller";
import { readDiscovery, readReleasedSurfaces } from "./discovery";
import { readAllSpaces, readFrameTimeZone, readProfile } from "./frame";
import { readNamespaces } from "./namespace";
import { readSignInMethods } from "./sign-in-methods";

export type TokensPageSpace = {
  readonly id: string;
  readonly name: string;
  readonly readOnly: boolean;
};

export type TokensPageNamespace = {
  readonly id: string;
  readonly slug: string;
  readonly name: string;
  readonly kind: "org" | "personal";
  readonly readOnly: boolean;
  readonly spaces: readonly TokensPageSpace[];
};

export type TokensPageToken = {
  readonly id: string;
  readonly name: string;
  readonly namespaceId: string;
  readonly namespaceName: string;
  readonly spaceId: string | null;
  readonly spaceName: string | null;
  readonly can: TokenGrant;
  readonly state: TokenWireState;
  readonly reason: string | null;
  readonly createdAt: string;
  readonly expiresAt: string;
  readonly lastUsedAt: string;
  readonly current: boolean;
};

export type TokensPageTerminal = {
  readonly id: string;
  readonly device: string;
  readonly namespaceId: string;
  readonly namespaceName: string;
  readonly createdAt: string;
  readonly lastUsedAt: string;
  readonly current: boolean;
};

export type TokensProofCapabilities = {
  readonly canVerifyPassword: boolean;
  readonly recoveryHref?: string;
  readonly googleProvider: boolean;
};

export type TokensPageData = {
  readonly readAt: string;
  readonly timeZone: string;
  readonly namespaces: readonly TokensPageNamespace[];
  readonly tokens: readonly TokensPageToken[];
  readonly terminals: readonly TokensPageTerminal[];
  readonly proof: TokensProofCapabilities;
};

function isNamespaceRefusal(error: unknown): boolean {
  return (
    error instanceof WebApiError &&
    error.kind === "problem" &&
    (error.status === 403 || error.status === 501)
  );
}

async function listAllTokens(namespaceId: string) {
  const items = [];
  let cursor: string | undefined;
  do {
    const page = await call(listTokens, {
      namespace: namespaceId,
      limit: 100,
      cursor,
    });
    items.push(...page.items);
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return items;
}

async function readProofCapabilities(): Promise<TokensProofCapabilities> {
  const [discovery, released] = await Promise.all([
    readDiscovery(),
    readReleasedSurfaces(),
  ]);
  const hasPasswordMethod = discovery.capabilities.sign_in_methods.password;
  const sessionRuns = discovery.capabilities.flow_modes.session_token === "run";
  const hasBotCheck = discovery.capabilities.bot_check !== null;
  const profileReleased = isReleased("profile", released);
  const securityReleased = isReleased("sign_in_security", released);
  const recoveryHref =
    discovery.capabilities.account.includes("recovery") &&
    isReleased("recovery", released)
      ? webAddress(host.bases, routePath("forgot_password")).href
      : undefined;
  const hasGoogleOidc =
    isReleased("social_sign_in", released) &&
    discovery.capabilities.sign_in_methods.oidc.some(
      ({ id }) => id === "google",
    );

  if (!securityReleased) {
    return { canVerifyPassword: false, recoveryHref, googleProvider: false };
  }

  const [identities, profile] = await Promise.all([
    readSignInMethods().catch((error: unknown) => {
      if (isNamespaceRefusal(error)) return null;
      throw error;
    }),
    profileReleased
      ? readProfile().catch((error: unknown) => {
          if (isNamespaceRefusal(error)) return null;
          throw error;
        })
      : Promise.resolve(null),
  ]);

  const hasPassword = identities?.password !== null && identities !== null;
  const hasLogin = profile
    ? emailSignInOnly(discovery)
      ? profile.email !== null
      : profile.email !== null || profile.username.length > 0
    : false;
  const googleProvider =
    hasGoogleOidc &&
    Boolean(
      identities?.identities.some(({ provider }) => provider === "google"),
    );

  return {
    canVerifyPassword:
      hasPasswordMethod &&
      sessionRuns &&
      !hasBotCheck &&
      hasPassword &&
      hasLogin,
    recoveryHref,
    googleProvider,
  };
}

export async function readTokensPage(): Promise<TokensPageData> {
  const [t, rawNamespaces, released, proof] = await Promise.all([
    getTranslations(),
    readNamespaces(),
    readReleasedSurfaces(),
    readProofCapabilities(),
  ]);
  const timeZone = await readFrameTimeZone(released);
  const spacesReleased = isReleased("space_pages", released);

  const perNamespace = await Promise.all(
    rawNamespaces.map(async (item) => {
      const displayName = namespaceName(t, item);
      let items;
      try {
        items = await listAllTokens(item.id);
      } catch (error) {
        if (isNamespaceRefusal(error)) return null;
        throw error;
      }
      const [detail, spaces] = await Promise.all([
        call(getNamespace, { namespace: item.id }).catch((error: unknown) => {
          if (isNamespaceRefusal(error)) return null;
          throw error;
        }),
        spacesReleased
          ? readAllSpaces(item.id).catch((error: unknown) => {
              if (isNamespaceRefusal(error)) return [];
              throw error;
            })
          : Promise.resolve([]),
      ]);
      const permissions = detail?.permissions ?? [];
      // Space-level viewer roles only restrict space-scoped tokens; org-wide Viewer caps surface on create via 403 token.viewer_read_only.
      const readOnly =
        detail !== null && !permissions.includes("write_content");
      const mappedSpaces: TokensPageSpace[] = spaces.map((space) => ({
        id: space.id,
        name: space.name,
        readOnly: space.role === "viewer",
      }));
      return {
        namespace: {
          id: item.id,
          slug: item.slug,
          name: displayName,
          kind: item.kind,
          readOnly,
          spaces: mappedSpaces,
        } satisfies TokensPageNamespace,
        spaceNames: new Map(
          mappedSpaces.map((space) => [space.id, space.name]),
        ),
        items,
      };
    }),
  );

  const namespaces: TokensPageNamespace[] = [];
  const tokens: TokensPageToken[] = [];
  const terminals: TokensPageTerminal[] = [];

  for (const entry of perNamespace) {
    if (!entry) continue;
    namespaces.push(entry.namespace);
    for (const item of entry.items) {
      if (item.kind === "token") {
        tokens.push({
          id: item.id,
          name: item.name,
          namespaceId: entry.namespace.id,
          namespaceName: entry.namespace.name,
          spaceId: item.space,
          spaceName: item.space
            ? (entry.spaceNames.get(item.space) ?? null)
            : null,
          can: item.can,
          state: item.state,
          reason: item.reason,
          createdAt: item.created_at,
          expiresAt: item.expires_at,
          lastUsedAt: item.last_used_at,
          current: item.current,
        });
      } else {
        terminals.push({
          id: item.id,
          device: item.device,
          namespaceId: entry.namespace.id,
          namespaceName: entry.namespace.name,
          createdAt: item.created_at,
          lastUsedAt: item.last_used_at,
          current: item.current,
        });
      }
    }
  }

  return {
    readAt: new Date().toISOString(),
    timeZone,
    namespaces,
    tokens,
    terminals,
    proof,
  };
}
