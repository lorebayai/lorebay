import type { OnceToken } from "@lorebay/ui/secret-once-field";

export type TokenGrant = "read" | "read-write";
export type TokenExpiry = "7d" | "30d" | "90d" | "365d";
export type TokenState =
  "active" | "waiting" | "held" | "stopped" | "revoked" | "expired";

export const TOKEN_EXPIRIES: readonly TokenExpiry[] = [
  "7d",
  "30d",
  "90d",
  "365d",
];

export const TOKEN_NAME_MAX_LENGTH = 64;
const tokenNamePattern = /^[a-z0-9-]+$/u;

export function isValidTokenName(name: string): boolean {
  return (
    name.length > 0 &&
    name.length <= TOKEN_NAME_MAX_LENGTH &&
    tokenNamePattern.test(name)
  );
}

export function isEndedTokenState(state: TokenState): boolean {
  return state === "stopped" || state === "revoked" || state === "expired";
}

export function isExpiringSoon(daysLeft: number, state: TokenState): boolean {
  return state === "active" && daysLeft <= 7;
}

export type TokenRecord = {
  id: string;
  name: string;
  namespaceId: string;
  namespace: string;
  lastUsed: string;
  lastUsedInline: string;
  createdAt: string;
  createdLabel: string;
  current?: boolean;
} & (
  | { kind: "terminal" }
  | {
      kind: "token";
      spaceId: string | null;
      space: string | null;
      can: TokenGrant;
      expiresAt: string;
      expiresLabel: string;
      daysLeft: number;
      neverUsed: boolean;
      state: TokenState;
      reason: string | null;
    }
);

export type TokenNamespace = {
  id: string;
  name: string;
  kind?: "org" | "personal";
  readOnly?: boolean;
  readOnlyReason?: string;
  spaces: readonly {
    id: string;
    name: string;
    readOnly?: boolean;
    readOnlyReason?: string;
  }[];
};

export type TokenDraft = {
  name: string;
  namespaceId: string;
  spaceId: string;
  can: TokenGrant;
  expires: TokenExpiry;
};

export type TokenProofOptions = {
  recoveryHref?: string;
  googleHref?: string;
};

export type TokenDialog =
  | {
      kind: "create";
      draft: TokenDraft;
      error?: string;
      busy?: boolean;
    }
  | {
      kind: "proof";
      draft: TokenDraft;
      error?: string;
      busy?: boolean;
    }
  | {
      kind: "detail";
      tokenId: string;
    }
  | {
      kind: "end";
      targetId: string;
      targetKind: TokenRecord["kind"];
    }
  | { kind: "receipt"; secret: OnceToken };

export function tokenDraftPolicy(
  draft: TokenDraft,
  namespaces: readonly TokenNamespace[],
) {
  const namespace = namespaces.find(({ id }) => id === draft.namespaceId);
  const space = draft.spaceId
    ? namespace?.spaces.find(({ id }) => id === draft.spaceId)
    : undefined;
  const readOnly = Boolean(namespace?.readOnly || space?.readOnly);
  const readOnlyReason =
    space?.readOnlyReason ?? namespace?.readOnlyReason ?? undefined;
  const effectiveCan: TokenGrant = readOnly ? "read" : draft.can;
  const allowed = Boolean(namespace && (!draft.spaceId || space));
  return { namespace, space, readOnly, readOnlyReason, effectiveCan, allowed };
}

export function tokenReach(
  item: TokenRecord,
  unavailableSpace?: string,
): string {
  if (item.kind === "token" && item.spaceId !== null) {
    const spaceLabel = item.space ?? unavailableSpace;
    return spaceLabel ? `${item.namespace} · ${spaceLabel}` : item.namespace;
  }
  return item.namespace;
}
