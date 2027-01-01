import type { Bases } from "../host";
import { routePath } from "../routes";
import { world } from "@lorebay/ui/story-data";
import { connectorCopy } from "../tables/connector";
import type {
  ConsentRequest,
  ConsentTool,
  OrgOption,
} from "../views/agents/joining/consent-view";

export const sampleBases = {
  web: "https://lorebay.example.com",
  api: "https://api.lorebay.example.com",
  mcp: "https://mcp.lorebay.example.com",
} satisfies Bases;

export type WaysInState =
  | "sign-up:default"
  | "sign-up:filled"
  | "sign-up:setup"
  | "sign-up:errors"
  | "sign-up:provider"
  | "sign-up:allowlist"
  | "sign-up:check-email"
  | "sign-up:already"
  | "sign-up:change"
  | "sign-up:confirm"
  | "sign-up:expired"
  | "sign-up:email-change"
  | "sign-up:email-changed-one"
  | "sign-up:email-changed"
  | "sign-up:slow"
  | "sign-up:offline"
  | "sign-up:loading"
  | "sign-up:worst-case"
  | "sign-in:default"
  | "sign-in:errors"
  | "sign-in:wrong"
  | "sign-in:ended"
  | "sign-in:uses-google"
  | "sign-in:unconfirmed"
  | "sign-in:unconfirmed-sent"
  | "sign-in:rate"
  | "sign-in:provider"
  | "sign-in:allowlist"
  | "sign-in:unfinished"
  | "sign-in:link"
  | "sign-in:fresh"
  | "sign-in:fresh-wrong"
  | "sign-in:fresh-offline"
  | "sign-in:fresh-slow"
  | "sign-in:fresh-loading"
  | "sign-in:cli"
  | "sign-in:cli-auth"
  | "sign-in:cli-code"
  | "sign-in:cli-code-signed-out"
  | "sign-in:cli-code-error"
  | "sign-in:cli-elsewhere"
  | "sign-in:cli-lapsed"
  | "sign-in:cli-done"
  | "sign-in:cli-offline"
  | "sign-in:cli-slow"
  | "sign-in:cli-step"
  | "sign-in:cli-loading"
  | "sign-in:cli-worst-case"
  | "sign-in:deleted"
  | "sign-in:slow"
  | "sign-in:offline"
  | "sign-in:loading"
  | "sign-in:worst-case"
  | "forgot-password:default"
  | "forgot-password:errors"
  | "forgot-password:sent"
  | "forgot-password:google-only"
  | "forgot-password:unknown"
  | "forgot-password:slow"
  | "forgot-password:offline"
  | "forgot-password:loading"
  | "forgot-password:worst-case"
  | "new-password:default"
  | "new-password:for-account"
  | "new-password:switch-account"
  | "new-password:confirm"
  | "new-password:confirm-for-account"
  | "new-password:confirm-switch-account"
  | "new-password:weak"
  | "new-password:unchanged"
  | "new-password:expired"
  | "new-password:saved"
  | "new-password:slow"
  | "new-password:offline"
  | "new-password:loading"
  | "new-password:worst-case";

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
      name: `${cast.name}'s org`,
      letter: cast.initial,
      tone: "tint-1",
    },
  ];
}

export function waysInCliNamespaces(cast: WaysInFixture) {
  const host = new URL(sampleBases.web).host;
  const worst = cast === waysInFixture.worst;
  const slugs = {
    org: worst ? world.worstCase.org.slug : world.org.slug,
    pinecrest: worst
      ? "mueller-luedenscheidt-verwaltungsgesellschaft-mbh"
      : "pinecrest",
    personal: worst ? "aleksandra-wisniewska-kowalczyk" : world.me.personal,
  };
  return waysInNamespaces(cast).map(({ id, name }) => ({
    id,
    name,
    address: `${host}${routePath("namespace", { namespace: slugs[id as keyof typeof slugs] })}`,
  }));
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
  "add-tool-web": "Add a tool that returns to a website",
  "add-tool-long-domain": "Add a tool with a long domain",
  "add-agent": "Add a second agent",

  canceled: "Canceled",
  "add-canceled": "Nothing was added",
  lapsed: "Link lapsed",
  "wrong-account": "Signed in to another account",
  "expires-on-connect": "Link lapses when connecting",
  connected: "Connected",
  "connected-local": "Claude Code connected",
  "connected-unverified": "Unverified tool connected",
  "from-document": "App from a document",
  "from-document-local": "App from a document on this computer",
  refused: "Refused app",
  "added-tool": "Tool added",
  "added-agent": "Agent added",
  "choose-org": "Choose the org",
  "choose-posting": "Where does this tool post?",
  "posts-shared": "In a shared team channel",
  "declared-shared": "Declared shared channel",
  "declared-private": "Verified personal tool",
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
const consentMcpHost = new URL(sampleBases.mcp).host;

export const consentTools = {
  codex: {
    name: "Codex",
    mark: "codex",
    verified: true,
    strength: "verified",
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
    strength: "verified",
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
    strength: "self_described",
    returnsTo: { kind: "computer" },
    terms: { vendor: "Cursor", href: "https://cursor.com/terms" },
  },
  ledger: {
    name: "Ledger",
    verified: false,
    strength: "declared",
    returnsTo: { kind: "web", domain: "ledger.example" },
  },
  ledgerLongDomain: {
    name: "Ledger",
    verified: false,
    strength: "declared",
    returnsTo: {
      kind: "web",
      domain: "sign-in.reconciliation.finance-operations.ledger.example",
    },
  },
  fromDocument: {
    name: "Claude",
    mark: "claude",
    verified: true,
    strength: "verified",
    returnsTo: { kind: "web", domain: "claude.ai" },
    documentHost: "claude.ai",
    terms: {
      vendor: "Claude",
      href: "https://www.anthropic.com/legal/consumer-terms",
    },
  },
  fromDocumentLocal: {
    name: "Ledger Desktop",
    verified: false,
    strength: "declared",
    returnsTo: { kind: "computer" },
    documentHost: "desktop.ledger.example",
  },
} satisfies Record<string, ConsentTool>;

export const consentFixture = {
  org: {
    name: world.org.name,
    initial: world.org.initial,
    tone: "inverse",
    address: `${consentMcpHost}/${world.org.slug}`,
  },
  viewer: viewer.name,
  wrongAccount: `You're signed in as ${person("jordan").email}. This account can't use this connection.`,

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
    connectedTool: "Claude",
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
    address: `${consentMcpHost}/li`,
  },
  worst: {
    person: world.worstCase.longNonLatinName,
    tool: "NorthwindEnterpriseAutomationConnector",
    org: world.worstCase.org.name,
    initial: world.worstCase.org.initial,
    address: `${consentMcpHost}/${world.worstCase.org.slug}`,
  },
} as const satisfies {
  connect: ConsentRequest;
  addTool: ConsentRequest;
  addAgent: ConsentRequest;
} & Record<string, unknown>;

export const consentNamespaces = [
  {
    id: world.org.id,
    ...consentFixture.org,
    letter: consentFixture.org.initial,
  },
  {
    id: "org-demo-2",
    ...consentFixture.org,
    letter: consentFixture.org.initial,
    address: consentFixture.worst.address,
  },
] satisfies readonly OrgOption[];

export const connectorFixture = {
  ...connectorCopy["claude-app"],
  address: `${sampleBases.mcp}/${world.org.slug}`,
  shortAddress: `${sampleBases.mcp}/li`,
  longAddress: `${sampleBases.mcp}/northwind-industries-holdings-international-operations-and-customer-success`,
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
