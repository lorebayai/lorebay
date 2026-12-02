import type { Bases } from "@lorebay/web/server";

/** The authority the CLI and the browser trust for the server's certificate. */
export interface Authority {
  /** Path to the authority's PEM certificate. */
  readonly certificate: string;
}

/** A Mailpit-compatible mailbox where the target's stack catches email. */
export interface Mailbox {
  readonly url: string;
}

/** The timers a target set that discovery doesn't publish. */
export interface Facts {
  readonly resendCooldownMs?: number;
}

export interface Person {
  readonly username: string;
  readonly password: string;
}

export interface Org {
  readonly slug: string;
  readonly people: readonly Person[];
}

/** A server the journeys run against; the suite reads everything else from discovery. */
export interface Target {
  readonly bases: Bases;
  /** Path to the `lorebay` binary under test. */
  readonly cli: string;
  readonly authority: Authority;
  readonly mailbox?: Mailbox;
  /** Capability names this target must publish. */
  readonly expects: readonly string[];
  readonly facts: Facts;
  /** Makes an org with `people` people who can sign in, used by no other journey. */
  makeOrg(people: number): Promise<Org>;
}
