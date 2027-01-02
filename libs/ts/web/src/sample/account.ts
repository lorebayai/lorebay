import { routePath } from "../routes";
import type { AccountPageProps } from "../views/account/accounts/account-page";
import type { AppearancePreferences } from "../views/account/accounts/appearance/appearance-view";
import type {
  AuthenticatorSetup,
  BrowserSession,
  SecurityDialog,
  SecurityMethod,
} from "../views/account/accounts/sign-in-and-security/security-model";
import { world } from "@lorebay/ui/story-data";
import { personalSettingsLinks } from "./personal-settings-links";
import { personalSpaceNamespace } from "./personal-space";
import type {
  TokenDraft,
  TokenRecord,
  TokenNamespace,
} from "../views/account/accounts/tokens/token-model";

export const accountLinks = {
  ...personalSettingsLinks,
  newToken: `${personalSettingsLinks.tokens}#new`,
  tokenReference: `${personalSettingsLinks.api}#what-a-token-can-read-and-write`,
  signIn: routePath("sign_in"),
  signUp: routePath("sign_up"),
  support: "/help/contact",
  goals: routePath("goals", { namespace: world.org.slug, space: "crew" }),
};

export function accountPageState(state: string): AccountPageProps["state"] {
  switch (state) {
    case "loading":
    case "offline":
    case "no-access":
      return state;
    case "not-found":
      return "unknown";
    default:
      return undefined;
  }
}

export function appearanceFor(state: string): AppearancePreferences {
  return {
    theme: state === "dark" || state === "light" ? state : "system",
    lessMotion: state === "less-motion",
    largerText: state === "larger-text",
    underlineLinks: state === "underlined-links",
  };
}

export const previewCode = "246810";
export const previewWrongCode = "173902";
export const previewBackup = "demo-code";
export const authenticatorCodeRule =
  "Enter the 6-digit code from your authenticator app.";
export const accountProviders = {
  google: { id: "google", name: "Google" },
  github: { id: "github", name: "GitHub" },
} as const;

export const sixProviders = [
  ...Object.values(accountProviders),
  { id: "staff", name: "Rowanfield staff" },
  { id: "lab", name: "Example Lab" },
  { id: "partners", name: "Example Partners" },
  { id: "foundation", name: "Example Foundation for Regional Research" },
];

const previewSetupKey = "JBSWY3DPEHPK3PXP";
const previewSetupUri = `otpauth://totp/Lorebay:${encodeURIComponent(world.me.email)}?secret=${previewSetupKey}&issuer=Lorebay`;
export const setupData: AuthenticatorSetup = {
  codeRule: authenticatorCodeRule,
  codeFormat: "six-digits",
  key: previewSetupKey,
  qrPayload: previewSetupUri,
  authenticatorHref: previewSetupUri,
};

const regularBrowsers = [
  {
    id: "current",
    name: "Chrome on macOS",
    lastSignIn: "today at 9:42 AM",
    current: true,
  },
  {
    id: "safari",
    name: "Safari on iOS",
    lastSignIn: "Nov 23 at 6:20 PM",
    mobile: true,
  },
  {
    id: "firefox",
    name: "Firefox on Windows",
    lastSignIn: "Oct 30 at 8:10 AM",
  },
] satisfies BrowserSession[];
const unknownBrowsers = [
  {
    id: "unknown-browser",
    name: "An unknown browser on Windows",
    lastSignIn: "Nov 22 at 2:18 PM",
  },
  {
    id: "unknown-system",
    name: "Firefox on an unknown system",
    lastSignIn: "Nov 21 at 3:53 PM",
  },
];

export function browsersFor(state: string): readonly BrowserSession[] {
  if (
    [
      "current-only",
      "backup-codes",
      "setup-complete",
      "signed-out",
      "recovered",
      "recovered-last",
    ].includes(state)
  )
    return regularBrowsers.slice(0, 1);
  if (state === "unknown-browser")
    return [...regularBrowsers, ...unknownBrowsers];
  if (state !== "worst-case") return regularBrowsers;
  const names = [
    "Chrome on Windows",
    "Edge on Windows",
    "Safari on iPadOS",
    "Firefox on Linux",
  ];
  return [
    ...regularBrowsers,
    ...unknownBrowsers,
    ...Array.from({ length: 25 }, (_, index) => ({
      id: `earlier-${String(index)}`,
      name: names[index % names.length] ?? "Chrome on Windows",
      lastSignIn: `Oct ${String(28 - index)} at 10:08 AM`,
      mobile: index % 4 === 2,
    })),
  ];
}

export const longAccountEmail =
  "elena.ortiz.product.operations@rowanfield.design.example";

export function securityMethods(
  state: string,
  email: string,
): SecurityMethod[] {
  const passwordAbsent = state === "only-method" || state === "set-password";
  return [
    {
      method: { kind: "password" },
      value: passwordAbsent ? undefined : "Oct 2",
      change: passwordAbsent ? "set" : "change",
    },
    {
      method: { kind: "provider", provider: accountProviders.google },
      value: email,
      change: passwordAbsent ? undefined : "unlink",
      blockedReason: passwordAbsent
        ? "You can't unlink your only way to sign in."
        : undefined,
    },
    {
      method: { kind: "provider", provider: accountProviders.github },
      change: "link",
    },
  ];
}

export const previewFirstCodes = [
  "4f7k-2m9q",
  "8d3h-7c1x",
  "b6t2-9w4e",
  "3n8r-5j6v",
  "q2x7-8p4m",
  "7h5c-1k9d",
  "m3e8-6v2t",
  "9r4w-2b7n",
  "k8j3-5x1q",
  "2p6m-7d9h",
];
export const previewRotatedCodes = [
  "5m2k-8n6f",
  "7g1t-4p3q",
  "6w4e-9j2s",
  "2r8h-5k1v",
  "3x6c-7m5a",
  "9d7p-6q4b",
  "1s5y-9e3f",
  "4b8n-2v7k",
  "6t3a-8h9c",
  "8p2j-1w4m",
];
export const wrongAuthenticator =
  "That code didn't work. Enter the newest code from your app.";
export const lockedAuthenticator = "Too many tries. Try again at 9:58 AM.";

export const codeSetup = { ...setupData, initialStep: "code" } as const;
export const expiredSetup: AuthenticatorSetup = {
  ...codeSetup,
  verification: {
    status: "locked",
    retryAt: "2026-11-20T08:00:01Z",
    retryTime: "12:01 AM",
  },
};
const longSetupKey = `${previewSetupKey}MFRGGZDFMZTWQ2LK`;
const longSetupUri = `otpauth://totp/Lorebay:${encodeURIComponent(longAccountEmail)}?secret=${longSetupKey}&issuer=Lorebay`;
const longAuthenticatorSetup = {
  ...setupData,
  key: longSetupKey,
  qrPayload: longSetupUri,
  authenticatorHref: longSetupUri,
};

export const initialSecurityDialogs: Readonly<Record<string, SecurityDialog>> =
  {
    setup: { kind: "setup", setup: setupData },
    "setup-qr": { kind: "setup", setup: { ...setupData, initialManual: true } },
    "setup-unlocked": { kind: "setup", setup: expiredSetup },
    "setup-long": { kind: "setup", setup: longAuthenticatorSetup },
    "setup-no-link": {
      kind: "setup",
      setup: {
        ...setupData,
        qrPayload: undefined,
        authenticatorHref: undefined,
      },
    },
    "setup-no-backup": {
      kind: "setup",
      setup: { ...setupData, backupCodesOffered: false },
    },
    "setup-plain": {
      kind: "setup",
      setup: {
        ...codeSetup,
        codeFormat: undefined,
        codeRule:
          "Enter the code displayed by your authenticator, including any letters.",
      },
    },
    "setup-partial": {
      kind: "setup",
      setup: { ...codeSetup, verification: { value: previewCode.slice(0, 4) } },
    },
    "setup-code": { kind: "setup", setup: codeSetup },
    "setup-checking": {
      kind: "setup",
      busy: true,
      setup: {
        ...codeSetup,
        verification: { status: "verifying", value: previewCode },
      },
    },
    "wrong-code": {
      kind: "setup",
      setup: { ...codeSetup, verification: { status: "wrong", attempt: 1 } },
    },
    "locked-code": {
      kind: "setup",
      setup: {
        ...codeSetup,
        verification: { status: "locked", retryTime: "9:58 AM" },
      },
    },
    "locked-no-time": {
      kind: "setup",
      setup: { ...codeSetup, verification: { status: "locked" } },
    },
    "setup-no-answer": {
      kind: "setup",
      setup: {
        ...codeSetup,
        verification: {
          status: "other",
          value: previewCode,
          message: "We didn’t hear back. The change may have gone through.",
        },
      },
    },
    "setup-other": {
      kind: "setup",
      setup: {
        ...codeSetup,
        verification: {
          status: "other",
          value: previewCode,
          message:
            "Your session needs a fresh sign-in to complete this change.",
        },
      },
    },
    "setup-done": { kind: "setup-done" },
    "replacement-codes": {
      kind: "backup",
      codes: { id: "preview-backup-replacement", values: previewRotatedCodes },
    },
    "backup-codes": {
      kind: "backup",
      stage: "authenticator-setup",
      codes: { id: "preview-backup-initial", values: previewFirstCodes },
    },
    remove: { kind: "remove", codeRule: authenticatorCodeRule },
    "remove-required": { kind: "remove", codeRule: authenticatorCodeRule },
    "new-codes": { kind: "new", codeRule: authenticatorCodeRule },
    "sign-out": { kind: "sign-out" },
    "set-password": { kind: "password", isNew: true },
    "change-password": { kind: "password", isNew: false },
    "refused-save": {
      kind: "password",
      isNew: false,
      initialPassword: "rowanfield-preview",
      error: "Choose a password you don’t use here already.",
    },
    "link-provider": {
      kind: "provider",
      change: "link",
      provider: accountProviders.github,
    },
    "link-refused": {
      kind: "provider",
      change: "link",
      provider: accountProviders.github,
      refused: true,
    },
    "unlink-provider": {
      kind: "provider",
      change: "unlink",
      provider: accountProviders.google,
      address: "elena@rowanfield.example",
    },
  };

type Token = Extract<TokenRecord, { kind: "token" }>;
const mask = "exam…-82";
export const previewToken = "example-only-token-unusable-82";

function ends(date: string) {
  const label = new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    timeZone: "UTC",
  }).format(new Date(date));
  return { date, label };
}

const ordinaryTokens: readonly Token[] = [
  {
    kind: "token",
    id: "ci-export",
    name: "ci-export",
    namespace: world.org.name,
    scope: "read",
    expiry: ends("2026-12-18"),
    lastUsed: "2 hours ago",
    origin: "Settings",
    state: "active",
    masked: mask,
  },
  {
    kind: "token",
    id: "ops-digest",
    name: "ops-digest",
    namespace: world.org.name,
    space: "Ops",
    scope: "write",
    expiry: ends("2027-01-02"),
    lastUsed: "Yesterday",
    origin: "CLI, work-laptop",
    state: "active",
    masked: mask,
  },
  {
    kind: "token",
    id: "notes-sync",
    name: "notes-sync",
    namespace: personalSpaceNamespace.name,
    scope: "write",
    expiry: ends("2027-01-04"),
    lastUsed: "Never used",
    origin: "Settings",
    state: "active",
    masked: mask,
  },
];
const backfill: Token = {
  kind: "token",
  id: "backfill",
  name: "backfill",
  namespace: "Northwind",
  space: "Distribution",
  scope: "write",
  expiry: ends("2026-12-25"),
  lastUsed: "Never used",
  origin: "Settings",
  state: "waiting",
  reason: "waiting for a Northwind admin",
  masked: mask,
};
export const weeklyReport: Token = {
  kind: "token",
  id: "weekly-report",
  name: "weekly-report",
  namespace: world.org.name,
  scope: "read",
  expiry: ends("2026-12-25"),
  lastUsed: "Never used",
  origin: "Settings",
  state: "active",
  masked: mask,
};

function datesAfter(days: number) {
  return ends(
    new Date(Date.UTC(2026, 10, 25 + days)).toISOString().slice(0, 10),
  );
}
const sampleExpiries = ([7, 30, 90, 365] as const).map((days) => {
  const expiry = datesAfter(days);
  return {
    id: String(days),
    label: days === 365 ? "1 year" : `${String(days)} days`,
    dateLabel: expiry.label,
    date: expiry.date,
  };
});

const longTokenNames = [
  "Месячный отчет о передачах",
  "Relatórios de conformidade internacional e operações de distribuição",
  "InternationalResearchAndOperationsHandoverReport",
  "Forschungsdaten und Betriebsübergabe",
];
const longNamespaceNames = [
  "Northwind Industries Holdings International",
  "青山 デザイン共同研究室",
  "Juniper Works",
  "Atlantic Field Research",
  "Tidewater Print",
  "Münchner Produktionsgemeinschaft",
  "Nival Supply",
  "Southbank Studio",
  "Lakehouse Press",
  "Bluewater",
];

export function accountTokens(state: string): Token[] {
  if (state === "none-yet" || state === "nothing-yet") return [];
  const tokens = ordinaryTokens
    .filter(({ id }) => state !== "revoked" || id !== "ci-export")
    .map((item): Token => {
      if (state === "expiring" && item.id === "ci-export")
        return { ...item, state: "expiring", expiry: ends("2026-11-26") };
      if (state === "held" && item.namespace === world.org.name)
        return {
          ...item,
          state: "held",
          reason: "held: Rowanfield requires two-step sign-in",
        };
      if (state === "stopped" && item.id === "ops-digest")
        return { ...item, state: "stopped", reason: "stopped: you left Ops" };
      if (
        ["org-rule-refuses", "org-rule-changed"].includes(state) &&
        item.namespace === world.org.name
      )
        return {
          ...item,
          state: "stopped",
          reason: "stopped: Rowanfield turned tokens off",
        };
      return item;
    });
  if (state === "waiting") tokens.push(backfill);
  if (state === "approved")
    tokens.push({ ...backfill, state: "active", reason: undefined });
  if (state === "declined")
    tokens.push({
      ...backfill,
      state: "stopped",
      reason: "stopped: a Northwind admin declined it",
    });
  if (state === "shown-once") tokens.push(weeklyReport);
  if (state === "worst-case") {
    for (let index = 0; tokens.length < 40; index += 1) {
      const name = longTokenNames[index % longTokenNames.length] ?? "Report";
      tokens.push({
        kind: "token",
        id: `sample-${String(index)}`,
        name: `${name} ${String(index + 1)}`,
        namespace: longNamespaceNames[index % 2] ?? world.org.name,
        scope: index % 2 === 0 ? "write" : "read",
        expiry: datesAfter(8 + index * 2),
        lastUsed: `${String(index + 2)} days ago`,
        origin: "Settings",
        state: "active",
        masked: mask,
      });
    }
  }
  return tokens;
}

export const accountTerminals: readonly Extract<
  TokenRecord,
  { kind: "terminal" }
>[] = [
  {
    kind: "terminal",
    id: "work-laptop",
    name: "work-laptop",
    namespace: world.org.name,
    lastUsed: "Just now",
  },
  {
    kind: "terminal",
    id: "build-box",
    name: "build-box",
    namespace: personalSpaceNamespace.name,
    lastUsed: "3 days ago",
  },
];

export function tokenNamespaces(state: string): TokenNamespace[] {
  const personal: TokenNamespace = {
    id: "personal",
    name: personalSpaceNamespace.name,
    spaces: [{ id: "notes", name: "Notes" }],
    expiries: sampleExpiries,
  };
  const org: TokenNamespace = {
    id: "ns-rowanfield",
    name: world.org.name,
    expiries: sampleExpiries.slice(0, 3),
    spaces: [
      { id: "ops", name: "Ops" },
      { id: "crew-launch", name: "Crew launch" },
      {
        id: "research",
        name: "Research",
        readOnlyReason:
          "You're a Viewer in Research, so a token there can only read.",
      },
    ],
  };
  const pinecrest: TokenNamespace = {
    id: "pinecrest",
    name: "Pinecrest",
    spaces: [{ id: "studio", name: "Studio" }],
    expiries: sampleExpiries,
    readOnlyReason:
      state === "org-viewer"
        ? "You're a Viewer in Pinecrest, so a token there can only read."
        : undefined,
  };
  const namespaces = [
    personal,
    ...(["org-rule-refuses", "org-rule-changed"].includes(state) ? [] : [org]),
    pinecrest,
  ];
  if (
    ["admin-ok", "max-expiry", "waiting", "approved", "declined"].includes(
      state,
    )
  )
    namespaces.push({
      id: "northwind",
      name: "Northwind",
      spaces: [{ id: "distribution", name: "Distribution" }],
      expiries: sampleExpiries.slice(0, 2),
      requiresApproval: true,
    });
  if (state === "worst-case")
    namespaces.push(
      ...longNamespaceNames.map((name, index) => ({
        id: `namespace-${String(index)}`,
        name,
        spaces: [
          { id: "research-and-operations", name: "Research and Operations" },
        ],
        expiries: sampleExpiries.slice(0, 3),
      })),
    );
  return namespaces;
}

export function tokenDraftFor(state: string): TokenDraft {
  return {
    name: "weekly-report",
    namespace:
      state === "org-viewer"
        ? "pinecrest"
        : state === "admin-ok"
          ? "northwind"
          : state === "org-rule-changed" || state === "org-rule-refuses"
            ? "personal"
            : "ns-rowanfield",
    space: state === "space-viewer" ? "research" : "",
    scope: "read",
    expiry: "30",
  };
}

export const tokenRefusal =
  "Your token couldn’t be created. Your choices are still here. Try again.";
export const tokenPolicyChanged =
  "Rowanfield turned personal tokens off. Choose another organization.";
