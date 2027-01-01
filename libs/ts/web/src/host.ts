import type { ComponentType } from "react";
import type { ZodObject } from "zod";

import type { Capabilities } from "./api/discovery";
import { isRouteId, routes, type HintKind } from "./routes";
import { isReservedRoot } from "./routes/reserved";
import type { WebAuth } from "./server/auth";
import type { WebSession } from "./server/session-cookie";
import type { Slots } from "./slots";

export type {
  AddPeopleForm,
  InboxKindChoice,
  MemberDisplayColumn,
  NavEntry,
  NotificationGroup,
  SlotAgent,
  SlotLimit,
  SlotPerson,
  SlotRequest,
  Slots,
  SlotWidget,
} from "./slots";

/** Each surface's base, as an origin with an optional path prefix. */
export interface Bases {
  readonly web: string;
  readonly api: string;
  readonly mcp: string;
  /** Unset, previews sit under the web base. */
  readonly previews?: string;
}

/** The brand the document presents to visitors. */
export interface Brand {
  readonly name: string;
}

/** An org role as the host presents it in the role picker. */
export interface HostRole {
  readonly badge?: string;
  readonly id: string;
  readonly label: string;
  readonly description: string;
  readonly surface?: string;
}

export function releasedRoles(
  roles: readonly HostRole[],
  released: ReadonlySet<string>,
) {
  return roles.filter(
    ({ surface }) => surface === undefined || released.has(surface),
  );
}

/** The release gates and page scope available to host content. */
export interface HostContext {
  readonly surfaces: ReadonlySet<string>;
  readonly capabilities: Capabilities;
  readonly namespace: {
    readonly id: string;
    readonly slug: string;
    readonly kind: "org" | "personal";
    readonly permissions: ReadonlySet<string>;
  } | null;
  readonly space: { readonly id: string; readonly slug: string } | null;
  /** The page's language, as a BCP 47 tag. */
  readonly locale: string;
}

/** Reads and changes a host's own org roles through its Web API. */
export interface HostRoleAdapter {
  /** Gives the host role ID for each listed person who holds one. */
  readRoles(
    namespace: string,
    personIds: string[],
  ): Promise<Record<string, string>>;
  /** Previews the change until the caller confirms it, reusing `idempotencyKey` across retries and fresh sign-in. Receives the namespace ID. `confirmation` is the shown preview's, absent if it had none. A confirming call the facts have outgrown answers with `applied: false` and the new preview. */
  changeRole(
    namespace: string,
    personId: string,
    roleId: string,
    confirm: boolean,
    idempotencyKey?: string,
    confirmation?: string,
  ): Promise<RoleChange>;
  /** Applies filters before paging by role rank, name and person ID. */
  listMembers?(
    namespace: string,
    page: { filters: MemberFilters; after?: string; limit: number },
  ): Promise<MemberPage>;
}

/** The result of previewing or applying a host role change. */
export interface RoleChange {
  readonly applied: boolean;
  readonly preview: readonly RoleChangeEffect[];
  readonly hostLines: readonly string[];
  /** Opaque; the confirming call gets it back unchanged. */
  readonly confirmation?: string;
  /** What the new role adds and takes away, a line each; shown where the dialog otherwise says the person keeps reading. */
  readonly access?: readonly string[];
}

/** Visible spaces in Core's order, then one count-only aggregate for Private spaces the caller isn't in.
 * A `space` record carries no agent list, so agents whose writing changes are named in `lines`. */
export type RoleChangeEffect =
  | {
      readonly kind: "space";
      readonly space: { readonly id: string; readonly name: string };
      readonly from: string;
      readonly to: string;
      readonly goals: readonly { readonly id: string; readonly key: string }[];
      readonly requests: number;
      readonly lines: readonly string[];
    }
  | {
      readonly kind: "private_spaces";
      readonly direction: "lowered" | "raised";
      readonly spaces: number;
      readonly goals: number;
      readonly requests: number;
      readonly lines: readonly string[];
    };

/** The role and name filters applied to the full members list. */
export interface MemberFilters {
  readonly role?: string;
  readonly q?: string;
}

/** A page of members in the host's order and its optional next cursor. */
export interface MemberPage {
  readonly members: readonly {
    readonly personId: string;
    readonly roleId: string;
  }[];
  readonly next?: string;
}

/** A host's own page or route handler, merged with the shared routes. */
export type HostRoute = HostPageRoute | HostHandlerRoute;

/** A host page with its audience, frame, navigation and refresh hints. */
export interface HostPageRoute {
  readonly id: string;
  readonly path: string;
  readonly surface?: string;
  readonly audience:
    "signed_in" | "signed_out" | "any" | { readonly permission: string };
  readonly frame: "shell" | "standalone";
  readonly nav?: "rail" | "spaces" | "tabs";
  readonly hints: readonly HintKind[];
  /** The page's name in `locale`; a page with one is listed in search. */
  readonly searchName?: (locale: string) => string;
}

/** A host handler with a path and an optional release gate. */
export interface HostHandlerRoute {
  readonly id: string;
  readonly path: string;
  readonly surface?: string;
  readonly handler: true;
}

/** Limits the reader's navigation and maps personal page IDs to supplied redirect addresses. */
export type NavMode = (ctx: HostContext) => {
  entries: readonly string[];
  redirects: Readonly<Record<string, string>>;
} | null;

/** A host's password rule, worded in the locale it is given. */
export type PasswordRule = {
  readonly sentence: string;
  readonly minLength: number;
  /** The most UTF-8 bytes the store takes, and the sentence for a longer password. */
  readonly tooLong?: {
    readonly sentence: string;
    readonly maxBytes: number;
  };
};

/** What a host passes the shared web. */
export interface Host {
  readonly brand: Brand;
  /** The languages the Host words its own pages in, as BCP 47 tags; must include `en`, the default. */
  readonly locales?: readonly string[];
  /** The Host's messages in one of `locales` or the test language `qaa`, under its own top-level key,
   * never `web`, `ui` or `brand`. What it lacks or fails to load for a language reads in English. */
  readonly messages?: (locale: string) => object | Promise<object>;
  readonly bases: Bases;
  readonly session: WebSession;
  readonly auth: WebAuth;
  /** The account store's rule in `locale`, on the hosted confirm and new password pages; without it they print none and check no length. */
  readonly passwordRule?: (locale: string) => PasswordRule;
  /** The sentence each code field of the second step's page states; unset, the fields state none. */
  readonly secondStepCodeRules?: (locale: string) => {
    readonly authenticator: string;
    readonly backup: string;
    /** Opt into the six-cell digit input only when the account store enforces exactly six digits. */
    readonly authenticatorFormat?: "six-digits";
  };
  /** Whether a host-run email change requires confirming both the current and new addresses. */
  readonly emailChangeConfirmBoth?: boolean;
  /** The org roles the role picker lists, in order, worded in `locale`. */
  readonly roles: (locale: string) => readonly HostRole[];
  readonly roleAdapter?: HostRoleAdapter;
  /** A browser-loadable logo URL for the displayed namespace ID, or no URL for its initial. */
  readonly namespaceLogo?: (
    namespaceId: string,
  ) => string | null | undefined | Promise<string | null | undefined>;
  readonly slots: Slots;
  readonly routes: readonly HostRoute[];
  readonly restrictedTo?: NavMode;
  /** The page `/` shows signed-out visitors, or an address it redirects them to; unset, sign-in. */
  readonly signedOutHome?: string | ComponentType;
  /** The host's own `WEB__` environment schema, checked with the shared settings at start. */
  readonly environment?: ZodObject;
}

/** Reports all host configuration problems, one per line. */
export class HostError extends Error {
  readonly problems: string[];

  constructor(problems: string[]) {
    super(problems.join("\n"));
    this.name = "HostError";
    this.problems = problems;
  }
}

const personalSettings = new Set([
  "profile",
  "security",
  "notifications",
  "appearance",
  "tokens",
  "webhooks",
  "export",
]);
const namespaceSettings = new Set(["members", "audit-log", "agents"]);

function routeShape(path: string): string {
  return path
    .split("/")
    .map((part) => (part.startsWith("[") && part.endsWith("]") ? "[*]" : part))
    .join("/");
}

const sharedPaths = new Set(
  Object.values(routes).map(({ path }) => routeShape(path)),
);

/** Throws a HostError for an invalid route or missing initial Core roles. */
export function checkHost(host: Host): void {
  const problems: string[] = [];
  const ids = new Set<string>();

  for (const { id, path } of host.routes) {
    const parts = path.split("/");
    const [prefix, first = "", second, third, fourth] = parts;
    const personalSection = first === "settings" ? second : undefined;
    const namespaceSection =
      first === "[namespace]" && second === "settings" ? third : undefined;
    const canonical =
      path === "/" ||
      (prefix === "" &&
        first !== "" &&
        !/[\\?#\s]/u.test(path) &&
        !parts
          .slice(1)
          .some((part) => part === "" || /^(?:\.|%2e){1,2}$/iu.test(part)));

    if (!canonical) {
      problems.push(`Host route ${path} needs a canonical path.`);
    } else if (
      (personalSection && personalSettings.has(personalSection)) ||
      (namespaceSection && namespaceSettings.has(namespaceSection))
    ) {
      problems.push(`Host route ${path} uses a Core settings section.`);
    } else if (
      path !== "/" &&
      !(namespaceSection && fourth === undefined) &&
      !isReservedRoot(first)
    ) {
      problems.push(`Host route ${path} needs a reserved first segment.`);
    }

    if (canonical && sharedPaths.has(routeShape(path)))
      problems.push(`Host route ${path} uses a shared route path.`);
    if (isRouteId(id) || ids.has(id))
      problems.push(`Host route ID ${id} is duplicated.`);
    ids.add(id);
  }

  if (host.locales && !host.locales.includes("en"))
    problems.push("Host locales must include en.");
  const [first, second] = host.roles("en");
  if (first?.id !== "admin" || second?.id !== "member") {
    problems.push("Host roles must start with admin, then member.");
  }

  if (problems.length > 0) throw new HostError(problems);
}
