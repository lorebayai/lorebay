import type { Bases } from "../host";
import { routePath } from "../routes";
import { world } from "@lorebay/ui/story-data";
import type { ConnectorDiagramCopy } from "@lorebay/ui/connector-diagrams";
import type {
  ConsentRequest,
  ConsentTool,
} from "../views/agents/joining/consent-view";
import type { OrgOption } from "../views/agents/joining/org-pick";

export const sampleBases = {
  web: "https://lorebay.example.com",
  api: "https://api.lorebay.example.com",
  mcp: "https://mcp.lorebay.example.com",
} satisfies Bases;

export const waysInStates = {
  "sign-up:default": "Sign up",
  "sign-up:filled": "Filled in",
  "sign-up:setup": "Sign up from a setup link",

  "sign-up:errors": "Errors at the fields",
  "sign-up:provider": "GitHub shares no address",
  "sign-up:allowlist": "Not on the list",
  "sign-up:check-email": "Sign up, check your email",
  "sign-up:already": "Has an account already (reads the same)",
  "sign-up:change": "Change the email address",
  "sign-up:confirm": "Confirm an email link",
  "sign-up:expired": "Link expired",
  "sign-up:email-change": "Confirm your new email",
  "sign-up:email-changed-one": "Confirmed at one address",
  "sign-up:email-changed": "Confirmed at both addresses",
  "sign-up:slow": "Slow",
  "sign-up:offline": "Offline",
  "sign-up:loading": "Loading",
  "sign-up:worst-case": "WorstCase",
  "sign-in:default": "Sign in",
  "sign-in:errors": "Errors at the fields",
  "sign-in:wrong": "Wrong password",
  "sign-in:uses-google": "Uses Google (reads the same)",
  "sign-in:unconfirmed": "Unconfirmed address",
  "sign-in:unconfirmed-sent": "Confirmation link sent again",
  "sign-in:rate": "Too many tries",
  "sign-in:provider": "GitHub shares no address",
  "sign-in:allowlist": "Not on the list",
  "sign-in:unfinished": "Sign-in didn't finish",
  "sign-in:link": "From a link",
  "sign-in:fresh": "Sign in again, for what",
  "sign-in:fresh-wrong": "Sign in again · wrong password",
  "sign-in:fresh-offline": "Sign in again · offline",
  "sign-in:fresh-slow": "Sign in again · slow",
  "sign-in:fresh-loading": "Sign in again · loading",
  "sign-in:cli": "The CLI and its code",
  "sign-in:cli-auth": "Sign in from the CLI",
  "sign-in:cli-code": "The CLI, code typed here",
  "sign-in:cli-code-signed-out": "The CLI, code typed in a signed-out browser",
  "sign-in:cli-code-error": "The CLI · enter the code",
  "sign-in:cli-elsewhere": "The CLI, another computer",
  "sign-in:cli-lapsed": "The CLI, code lapsed",
  "sign-in:cli-done": "The CLI is signed in",
  "sign-in:cli-offline": "The CLI · offline",
  "sign-in:cli-slow": "The CLI · slow",
  "sign-in:cli-loading": "The CLI · loading",
  "sign-in:cli-worst-case": "The CLI · WorstCase",
  "sign-in:deleted": "Account deleted",
  "sign-in:slow": "Slow",
  "sign-in:offline": "Offline",
  "sign-in:loading": "Loading",
  "sign-in:worst-case": "WorstCase",
  "forgot-password:default": "Empty form",
  "forgot-password:errors": "Error at the field",
  "forgot-password:sent": "Sent",
  "forgot-password:google-only": "Google only (reads the same)",
  "forgot-password:unknown": "Unknown address (reads the same)",
  "forgot-password:slow": "Slow",
  "forgot-password:offline": "Offline",
  "forgot-password:loading": "Loading",
  "forgot-password:worst-case": "WorstCase",
  "new-password:default": "Empty form",
  "new-password:confirm": "Confirm the link",
  "new-password:weak": "Too short",
  "new-password:unchanged": "Password unchanged",
  "new-password:expired": "Link expired",
  "new-password:saved": "Saved",
  "new-password:slow": "Slow",
  "new-password:offline": "Offline",
  "new-password:loading": "Loading",
  "new-password:worst-case": "WorstCase",
} as const;

export type WaysInState = keyof typeof waysInStates;

export const waysInAddresses = {
  link: routePath("knowledge_link", { token: "2fw9rj5a" }),
  cli: routePath("cli_code"),
  fresh: routePath("members", { namespace: world.org.slug }),
  inbox: routePath("inbox"),
  personal: routePath("namespace", { namespace: world.me.personal }),
  account: routePath("settings_security"),
  notifications: routePath("settings_notifications"),
} as const;

function person(id: string) {
  const found = world.people.find((entry) => entry.id === id);
  if (!found) throw new Error(`Missing from the Rowanfield cast: ${id}`);
  return found;
}

const worst = world.worstCase.long;
const jordan = person("jordan");

export const waysInFixture = {
  demo: {
    name: world.me.name,
    email: world.me.email,
    initial: world.me.initial,

    otherEmail: "elena@personal.example",
    jordan: { name: jordan.name, email: jordan.email, initial: jordan.initial },
    alex: person("alex").name,
    org: world.org.name,
    orgInitial: world.org.initial,
    otherOrg: "Pinecrest",
    device: "Elena's MacBook Pro",
    headless: "rowanfield-build-1",
  },
  worst: {
    name: worst.name,
    email: worst.email,
    initial: worst.initial,

    otherEmail: "aleksandra.wisniewska-kowalczyk.personal@mail.example.com",
    jordan: { name: worst.name, email: worst.email, initial: worst.initial },
    alex: world.worstCase.longNonLatinName,
    org: world.worstCase.org.name,
    orgInitial: world.worstCase.org.initial,
    otherOrg: "Müller-Lüdenscheidt Verwaltungsgesellschaft mbH",
    device: "Aleksandra Wiśniewska-Kowalczyk's MacBook Pro 16-inch (Wrocław)",
    headless: "northwind-industries-build-runner-eu-central-1",
  },
};

export type WaysInFixture = (typeof waysInFixture)[keyof typeof waysInFixture];

export function waysInNamespaces(cast: WaysInFixture): readonly OrgOption[] {
  return [
    { id: "org", name: cast.org, letter: cast.orgInitial, tone: "inverse" },
    {
      id: "pinecrest",
      name: cast.otherOrg,
      letter: cast.otherOrg[0] ?? "P",
      tone: "tint-2",
    },
    {
      id: "personal",
      name: cast.name,
      letter: cast.initial,
      tone: "tint-1",
      description: "Your personal namespace",
    },
  ];
}

export const waysInPassword = "walnut-harbor-9";
export const waysInCliCode = "KQ7-4M2";

export const consentStates = {
  default: "The consent page",
  expanded: "What exactly, open",
  viewer: "Viewer, can only read",
  unverified: "Unverified app name",
  "this-computer": "Returns to this computer",
  "unknown-terms": "Unknown data terms",
  "add-tool": "Add a tool to Harbor",
  "add-agent": "Add a second agent",

  canceled: "Canceled",
  "add-canceled": "Nothing was added",
  lapsed: "Link lapsed",
  "expires-on-connect": "Link lapses when connecting",
  connected: "Connected",
  "connected-local": "Claude Code connected",
  "connected-unverified": "Unverified tool connected",
  "added-tool": "Tool added",
  "added-agent": "Agent added",
  "choose-org": "Choose the org",
  "choose-posting": "Where does this tool post?",
  "posts-privately": "Only to you",
  "posts-shared": "In a shared team channel",
  "declared-shared": "Declared shared channel",
  slow: "Slow",
  offline: "Offline",
  loading: "Loading",
  short: "Short values",
  "worst-case": "WorstCase",
} as const;

export const connectorStates = {
  default: "Two pictures, two values",
  copied: "Address copied",
  narrow: "Narrow",
  "no-address": "Malformed query",
  loading: "Loading",
  short: "Short values",
  "worst-case": "WorstCase",
} as const;

const harbor = world.agents.find((agent) => agent.id === "harbor");
const tide = world.agents.find((agent) => agent.id === "tide");
const viewer = world.people.find((entry) => entry.id === "dana");
if (!harbor || !tide || !viewer) throw new Error("Missing consent cast");

export const consentTools = {
  codex: {
    name: "Codex",
    mark: "codex",
    verified: true,
    returnsTo: { kind: "web", domain: "openai.com" },
    terms: {
      vendor: "Codex",
      href: "https://openai.com/policies/terms-of-use/",
    },
  },
  claudeCode: {
    name: "Claude Code",
    mark: "claude-code",
    verified: true,
    returnsTo: { kind: "computer" },
    terms: {
      vendor: "Claude",
      href: "https://www.anthropic.com/legal/consumer-terms",
    },
  },
  cursor: {
    name: "Cursor",
    mark: "cursor",
    verified: false,
    returnsTo: { kind: "computer" },
    terms: { vendor: "Cursor", href: "https://cursor.com/terms" },
  },
  ledger: {
    name: "Ledger",
    verified: false,
    returnsTo: { kind: "web", domain: "ledger.example" },
  },
} satisfies Record<string, ConsentTool>;

export const consentFixture = {
  org: { name: world.org.name, initial: world.org.initial, tone: "inverse" },
  viewer: viewer.name,

  connect: { kind: "connect", person: world.me.name },
  addTool: {
    kind: "add-tool",
    person: harbor.sponsor,
    agent: {
      name: harbor.name,
      initial: "H",
      tone: "tint-1",
      harness: harbor.harness,
    },
    connectedTool: "Claude app",
    asked: "just now",
  },
  addAgent: {
    kind: "add-agent",
    person: tide.sponsor,
    agent: {
      name: tide.name,
      initial: "T",
      tone: "tint-2",
      harness: tide.harness,
    },
    connectedAgent: harbor.name,
    asked: "just now",
  },
  short: {
    person: world.worstCase.short.name,
    tool: "Pi",
    org: "Li",
    initial: "L",
  },
  worst: {
    person: world.worstCase.longNonLatinName,
    tool: "NorthwindEnterpriseAutomationConnector",
    org: world.worstCase.org.name,
    initial: world.worstCase.org.initial,
  },
} as const satisfies {
  connect: ConsentRequest;
  addTool: ConsentRequest;
  addAgent: ConsentRequest;
} & Record<string, unknown>;

export const connectorFixture = {
  title: "Add Lorebay to your Claude workspace",
  name: "Lorebay",
  address: `${sampleBases.mcp}/${world.org.slug}`,
  shortAddress: `${sampleBases.mcp}/li`,
  longAddress: `${sampleBases.mcp}/northwind-industries-holdings-international-operations-and-customer-success`,
  diagrams: {
    app: "Claude",
    settings: "Admin settings",
    connectors: "Connectors",
    open: "Add custom",
    dialog: "Add custom connector",
    nameLabel: "Name",
    addressLabel: "Address",
    add: "Add",
    openCaption: "Admin settings › Connectors › Add custom",
    addCaption: "Paste the name and address, then Add",
    openAlt:
      "Claude's Admin settings, open at Connectors. Marker 1 is on Add custom.",
    addAlt:
      "Claude's Add custom connector dialog, with the name Lorebay and Lorebay's address typed in. Marker 2 is on Add.",
    addWithoutAddressAlt:
      "Claude's Add custom connector dialog, with the name Lorebay typed in and the address field empty. Marker 2 is on Add.",
  } satisfies ConnectorDiagramCopy,
};

const emailPattern = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

export function waysInEmailError(value: string) {
  if (!value.trim()) return "Enter your email address.";
  if (!emailPattern.test(value.trim()))
    return "Enter an email address like elena@rowanfield.example.";
  return undefined;
}

const challengePerson = person("jordan");
const challengePassword = "Riverbanks2026!";

export function signInChallengeDraft() {
  return { login: challengePerson.email, password: challengePassword };
}

export function signUpChallengeDraft() {
  return {
    name: challengePerson.name,
    email: challengePerson.email,
    password: challengePassword,
  };
}
