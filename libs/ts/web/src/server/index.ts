/** Each surface's base, as an origin with an optional path prefix. */
export interface Bases {
  readonly web: string;
  readonly api: string;
  readonly mcp: string;
  /** Unset, previews sit under the web base. */
  readonly previews?: string;
}

/** The capability set the server publishes in discovery, by capability name. */
export type Capabilities = Readonly<Record<string, unknown>>;

export interface WebSession {
  readonly accessToken: string;
  readonly expiresAt: Date;
}

/** Keeps the browser's session cookie. */
export interface SessionAdapter {
  /** Resolves to `undefined` when the request carries no session. */
  read(request: Request): Promise<WebSession | undefined>;
  refresh(session: WebSession): Promise<WebSession>;
  clear(): Promise<void>;
}

/** Runs an account flow on the shared page, or hands it off to the host's identity platform. */
export type AuthFlow =
  | {
      readonly kind: "form";
      readonly action: (form: FormData) => Promise<void>;
    }
  | {
      readonly kind: "hand_off";
      readonly start: (next: string) => Promise<string>;
    };

/** Runs or hands off each account flow, as its Flow mode in discovery sets. */
export interface AuthAdapter {
  readonly signIn: AuthFlow;
  readonly signUp: AuthFlow;
  readonly recover: AuthFlow;
  readonly signOut: AuthFlow;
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
