import type { OnceToken } from "@lorebay/ui/secret-once-field";

export type TokenAccess = "read" | "write";

export type TokenRecord = {
  id: string;
  name: string;
  namespace: string;
  lastUsed: string;
} & (
  | { kind: "terminal" }
  | {
      kind: "token";
      space?: string;
      scope: TokenAccess;
      expiry: { date: string; label: string };
      origin: string;
      masked: string;
      state: "active" | "expiring" | "waiting" | "held" | "stopped";
      reason?: string;
    }
);

type TokenState = Extract<TokenRecord, { kind: "token" }>["state"];

const tokenStates = {
  active: { label: "Active", tone: "on" },
  expiring: { label: "Expiring", tone: "risk" },
  waiting: { label: "Waiting", tone: "info" },
  held: { label: "Held", tone: "neutral" },
  stopped: { label: "Stopped", tone: "neutral" },
} satisfies Record<
  TokenState,
  { label: string; tone: "on" | "risk" | "info" | "neutral" }
>;

export function tokenState(state: TokenState) {
  return tokenStates[state];
}

export type TokenNamespace = {
  id: string;
  name: string;
  spaces: readonly { id: string; name: string; readOnlyReason?: string }[];
  expiries: readonly {
    id: string;
    label: string;
    dateLabel: string;
    date: string;
  }[];
  readOnlyReason?: string;
  requiresApproval?: boolean;
};

export type TokenDraft = {
  name: string;
  namespace: string;
  space: string;
  scope: TokenAccess;
  expiry: string;
};

export type TokenDialog =
  | {
      kind: "create";
      draft: TokenDraft;
      needsFreshSignIn?: boolean;
      error?: string;
      busy?: boolean;
    }
  | { kind: "fresh"; draft: TokenDraft; needsSecondStep?: boolean }
  | {
      kind: "verify";
      draft: TokenDraft;
      codeRule: string;
      error?: string;
      busy?: boolean;
    }
  | { kind: "reference" | "end" }
  | { kind: "receipt"; secret: OnceToken };

export function tokenDraftPolicy(
  draft: TokenDraft,
  namespaces: readonly TokenNamespace[],
) {
  const namespace = namespaces.find(({ id }) => id === draft.namespace);
  const space = namespace?.spaces.find(({ id }) => id === draft.space);
  const expiry = namespace?.expiries.find(({ id }) => id === draft.expiry);
  const restriction = namespace?.readOnlyReason ?? space?.readOnlyReason;
  const allowed = Boolean(
    namespace &&
    expiry &&
    (!draft.space || space) &&
    (!restriction || draft.scope === "read"),
  );
  return { namespace, space, expiry, restriction, allowed };
}

export function accessLabel(scope: TokenAccess) {
  return scope === "read" ? "Read" : "Read and write";
}

export function tokenReach(item: TokenRecord) {
  return item.kind === "token" && item.space
    ? `${item.namespace} · ${item.space}`
    : item.namespace;
}
