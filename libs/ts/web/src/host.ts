import type { AuthAdapter, SessionAdapter } from "./server";

/** Each surface's base, as an origin with an optional path prefix. */
export interface Bases {
  readonly web: string;
  readonly api: string;
  readonly mcp: string;
  /** Unset, previews sit under the web base. */
  readonly previews?: string;
}

/** A host's content for one slot, drawn from plain props. */
export type SlotFill = (props: Readonly<Record<string, unknown>>) => unknown;

export interface NavItem {
  readonly label: string;
  readonly href: string;
}

/** A host's fills, by the place on a shared page each sits. */
export interface Slots {
  readonly spaceBanner?: SlotFill;
  readonly membersHeader?: SlotFill;
  readonly memberRowEnd?: SlotFill;
  readonly navItems?: readonly NavItem[];
  readonly orgSwitcher?: SlotFill;
}

export interface Brand {
  readonly name: string;
}

/** A host's own page or route handler, merged with the shared routes. */
export interface HostRoute {
  readonly path: string;
}

/** What a host passes the shared web. */
export interface Host {
  readonly brand: Brand;
  readonly bases: Bases;
  readonly session: SessionAdapter;
  readonly auth: AuthAdapter;
  /** The org roles the role picker lists, in order. */
  readonly roles: readonly string[];
  readonly slots: Slots;
  readonly routes: readonly HostRoute[];
}
