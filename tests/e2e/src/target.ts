import type { Bases } from "@lorebay/web";
import type {
  WebAuthHarness,
  WebSessionHarness,
} from "@lorebay/web/conformance";

import type { Capability } from "./capabilities";

/** The certificate authority that signs the server's certificate. */
export interface Authority {
  /** Path to the authority's PEM certificate; absent when a public root signs the server's certificate. */
  readonly certificateFile?: string;
}

/** A Mailpit-compatible mailbox that catches the server's email. */
export interface Mailbox {
  /** The mailbox API's base URL. */
  readonly url: string;
}

/** The Core timer keys in server config, each by its full path. */
export const coreTimers = [
  "tasks.claim_lease",
  "tasks.advanced.quiet_early",
  "tasks.quiet",
  "requests.remind_after",
  "tasks.lapse",
  "emails.advanced.digest_every",
  "agents.advanced.flag_unused_after",
  "agents.disconnect_unused_after",
  "history.advanced.ended_sign_ins",
  "agents.advanced.unused_app_after",
] as const;

export type CoreTimer = (typeof coreTimers)[number];

/** Facts about the target that discovery doesn't publish. */
export interface Facts {
  /** Every configured Core timer, in milliseconds. */
  readonly timers: Readonly<Record<CoreTimer, number>>;
  /** How long the account store waits before it sends an email again, in milliseconds. */
  readonly resendCooldownMs?: number;
  /** Whether the web host offers more than one interface language. */
  readonly offersLanguageChoice?: boolean;
}

export interface Person {
  readonly username: string;
  /** What the person types to sign in, where the server takes an email; the username when absent. */
  readonly login?: string;
  readonly password: string;
}

export function loginOf(person: Person): string {
  return person.login ?? person.username;
}

/** An org with people who can sign in to it and whom no other journey uses. */
export interface Org {
  /** The org's namespace, which its MCP address ends in. */
  readonly slug: string;
  /** The org's name, as the CLI code page and the consent page show it. */
  readonly name: string;
  /** The web base of the server the org is on, where it isn't the target's own. */
  readonly web?: string;
  readonly people: readonly Person[];
}

/** How `makeOrg` makes an org. */
export interface OrgOptions {
  /** Puts the org on a server of its own, so `renameOrg` can rename it. */
  readonly own?: boolean;
  /** Runs the isolated server on database accounts instead of a users file. */
  readonly databaseAccounts?: boolean;
}

/** What a journey needs from a server that discovery can't say. */
export interface Target {
  /** Every surface base, or one base whose discovery answer lists the rest. */
  readonly bases: Bases | string;
  /** Path to the `lorebay` executable under test. */
  readonly cli: string;
  readonly authority: Authority;
  readonly mailbox?: Mailbox;
  /** Capabilities the server must publish; the run fails when discovery lacks one. */
  readonly expected: readonly Capability[];
  readonly facts: Facts;
  /** Gives an org with `people` people who can sign in and whom no other journey uses. */
  makeOrg(people: number, options?: OrgOptions): Promise<Org>;
  /** Supplies the web host's adapters and the fixtures its conformance cases need. */
  webAdapters(
    org: Org,
  ): Promise<{ session: WebSessionHarness; auth: WebAuthHarness }>;
  /** Renames an org `makeOrg` gave with `own` to `slug` and gives it back; sign-ins made before keep working. */
  renameOrg(org: Org, slug: string): Promise<Org>;
  /** Permits `email` to sign up when discovery publishes `sign_up === "allowlist"`. */
  allowSignUpAddress?(email: string): Promise<void>;
  /** A code the authenticator set up with `secret` shows now, where the server offers two-step sign-in. */
  secondStepCode?(secret: string): string;
  /** Stops what `makeOrg` started in this worker; the suite calls it once as the worker ends. */
  close?(): Promise<void>;
}
