import type { Bases } from "@lorebay/web";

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

/** Timers the target set that discovery doesn't publish. */
export interface Facts {
  /** How long the account store waits before it sends an email again, in milliseconds. */
  readonly resendCooldownMs?: number;
}

export interface Person {
  readonly username: string;
  readonly password: string;
}

/** An org with people who can sign in to it and whom no other journey uses. */
export interface Org {
  /** The org's namespace, which its MCP address ends in. */
  readonly slug: string;
  /** The org's name, as the CLI code page and the consent page show it. */
  readonly name: string;
  readonly people: readonly Person[];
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
  makeOrg(people: number): Promise<Org>;
}
