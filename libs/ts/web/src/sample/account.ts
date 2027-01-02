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
export const previewToken = "lby_sample_4Kq9vT2mXz7Rw1Nc8Hf3Jd6Ps0";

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
    id: "ops-digest",
    name: "ops-digest",
    namespaceId: "ns-rowanfield",
    namespace: world.org.name,
    spaceId: null,
    space: null,
    can: "read-write",
    expiresAt: "2027-03-02T00:00:00Z",
    expiresLabel: ends("2027-03-02").label,
    daysLeft: 60,
    lastUsed: "Used today",
    lastUsedInline: "used today",
    neverUsed: false,
    createdAt: "2026-12-01T00:00:00Z",
    createdLabel: "Dec 1",
    state: "active",
    reason: null,
  },
  {
    kind: "token",
    id: "ci-export",
    name: "ci-export",
    namespaceId: "ns-rowanfield",
    namespace: world.org.name,
    spaceId: null,
    space: null,
    can: "read",
    expiresAt: "2027-01-20T00:00:00Z",
    expiresLabel: ends("2027-01-20").label,
    daysLeft: 19,
    lastUsed: "Used today",
    lastUsedInline: "used today",
    neverUsed: false,
    createdAt: "2026-12-01T00:00:00Z",
    createdLabel: "Dec 1",
    state: "active",
    reason: null,
  },
  {
    kind: "token",
    id: "notes-sync",
    name: "notes-sync",
    namespaceId: "personal",
    namespace: personalSpaceNamespace.name,
    spaceId: null,
    space: null,
    can: "read",
    expiresAt: "2027-01-03T00:00:00Z",
    expiresLabel: ends("2027-01-03").label,
    daysLeft: 2,
    lastUsed: "Never used",
    lastUsedInline: "never used",
    neverUsed: true,
    createdAt: "2026-12-27T00:00:00Z",
    createdLabel: "Dec 27",
    state: "active",
    reason: null,
  },
];

const backfill: Token = {
  kind: "token",
  id: "backfill",
  name: "backfill",
  namespaceId: "northwind",
  namespace: "Northwind",
  spaceId: "distribution",
  space: "Distribution",
  can: "read-write",
  expiresAt: "2027-02-01T00:00:00Z",
  expiresLabel: ends("2027-02-01").label,
  daysLeft: 30,
  lastUsed: "Never used",
  lastUsedInline: "never used",
  neverUsed: true,
  createdAt: "2027-01-01T00:00:00Z",
  createdLabel: "Jan 1",
  state: "waiting",
  reason: "waiting for a Northwind admin",
};

export const weeklyReport: Token = {
  kind: "token",
  id: "weekly-report",
  name: "weekly-report",
  namespaceId: "ns-rowanfield",
  namespace: world.org.name,
  spaceId: null,
  space: null,
  can: "read",
  expiresAt: "2027-02-01T00:00:00Z",
  expiresLabel: ends("2027-02-01").label,
  daysLeft: 30,
  lastUsed: "Never used",
  lastUsedInline: "never used",
  neverUsed: true,
  createdAt: "2027-01-02T00:00:00Z",
  createdLabel: "Jan 2",
  state: "active",
  reason: null,
};

function datesAfter(days: number) {
  const iso = new Date(Date.UTC(2027, 0, 2 + days)).toISOString();
  return { iso, label: ends(iso).label };
}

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
  if (state === "one") return ordinaryTokens.slice(0, 1);
  if (state === "never-used") {
    return ordinaryTokens.map((item) =>
      item.id === "ci-export"
        ? {
            ...item,
            lastUsed: "Never used",
            lastUsedInline: "never used",
            neverUsed: true,
          }
        : item,
    );
  }
  const tokens = ordinaryTokens
    .filter(({ id }) => state !== "revoked" || id !== "ci-export")
    .map((item): Token => {
      if (state === "held" && item.namespace === world.org.name)
        return {
          ...item,
          state: "held",
          reason: "held: Rowanfield requires two-step sign-in",
        };
      if (state === "stopped" && item.id === "ops-digest")
        return { ...item, state: "stopped", reason: "stopped: you left Ops" };
      if (state === "long-name" && item.id === "ops-digest")
        return {
          ...item,
          name: "international-research-and-operations-handover-report-export",
        };
      return item;
    });
  if (state === "waiting") tokens.push(backfill);
  if (state === "shown-once") tokens.push(weeklyReport);
  if (state === "many" || state === "worst-case") {
    for (let index = 0; tokens.length < 18; index += 1) {
      const name = longTokenNames[index % longTokenNames.length] ?? "Report";
      const expiry = datesAfter(8 + index * 2);
      tokens.push({
        kind: "token",
        id: `sample-${String(index)}`,
        name:
          state === "worst-case"
            ? `${name} ${String(index + 1)}`
            : `script-job-${String(index + 1)}`,
        namespaceId: `namespace-${String(index % 2)}`,
        namespace: longNamespaceNames[index % 2] ?? world.org.name,
        spaceId: null,
        space: null,
        can: index % 2 === 0 ? "read-write" : "read",
        expiresAt: expiry.iso,
        expiresLabel: expiry.label,
        daysLeft: 8 + index * 2,
        lastUsed: `Used ${ends(new Date(Date.UTC(2026, 11, 20 - (index % 12))).toISOString()).label}`,
        lastUsedInline: `used ${ends(new Date(Date.UTC(2026, 11, 20 - (index % 12))).toISOString()).label}`,
        neverUsed: false,
        createdAt: "2026-11-10T00:00:00Z",
        createdLabel: "Nov 10",
        state: "active",
        reason: null,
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
    namespaceId: "ns-rowanfield",
    namespace: world.org.name,
    lastUsed: "Used today",
    lastUsedInline: "used today",
    createdAt: "2026-11-20T00:00:00Z",
    createdLabel: "Nov 20",
  },
  {
    kind: "terminal",
    id: "build-box",
    name: "build-box",
    namespaceId: "personal",
    namespace: personalSpaceNamespace.name,
    lastUsed: "Used Dec 12",
    lastUsedInline: "used Dec 12",
    createdAt: "2026-10-05T00:00:00Z",
    createdLabel: "Oct 5",
  },
];

export function tokenNamespaces(state: string): TokenNamespace[] {
  const personal: TokenNamespace = {
    id: "personal",
    name: personalSpaceNamespace.name,
    kind: "personal",
    spaces: [{ id: "notes", name: "Notes" }],
  };
  const org: TokenNamespace = {
    id: "ns-rowanfield",
    name: world.org.name,
    kind: "org",
    readOnly: state === "org-viewer",
    readOnlyReason:
      state === "org-viewer"
        ? "You can only read here, so your token can only read."
        : undefined,
    spaces: [
      { id: "ops", name: "Ops" },
      { id: "crew-launch", name: "Crew launch" },
      {
        id: "research",
        name: "Research",
        readOnly: true,
        readOnlyReason:
          "You're a Viewer in Research, so a token there can only read.",
      },
    ],
  };
  return [org, personal];
}

export function tokenDraftFor(state: string): TokenDraft {
  return {
    name: "weekly-report",
    namespaceId: "ns-rowanfield",
    spaceId: state === "space-viewer" ? "research" : "",
    can: "read",
    expires: "30d",
  };
}

export const tokenRefusal =
  "Your token couldn’t be created. Your choices are still here. Try again.";
export const tokenProofError = "Your password wasn’t accepted. Try again.";
