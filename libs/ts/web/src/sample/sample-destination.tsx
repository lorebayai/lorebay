import {
  createContext,
  lazy,
  Suspense,
  useContext,
  useId,
  useState,
  useSyncExternalStore,
  type MouseEvent,
} from "react";
import { FrameWebBase, type AppFrameProps } from "../shell/app-frame";
import {
  routeIsVisible,
  type RouteNavigation,
} from "../shell/route-navigation";
import { matchRoute, type RouteId } from "../routes";
import { everySurface } from "./frame";
import { sampleBases } from "./ways-in";
import type { SignedInStoryReader, StorySession } from "./space-story-route";
import {
  currentStoryReader,
  mayReadSpace,
  storySpaceMembership,
} from "./story-account";
import { world } from "@lorebay/ui/story-data";
import { sampleKnowledgeAlias, spaceKnowledgeRoot } from "./knowledge";
import type { SpaceAccess } from "./space-access";

const Destination = lazy(() => import("./sample-destination-view"));

export const SampleRoute = createContext<
  ((href: string, replace?: boolean) => void) | undefined
>(undefined);

export const SampleRouteRoot = createContext<
  ((href: string, replace?: boolean) => void) | undefined
>(undefined);

type RouteScope = Partial<Pick<RouteNavigation, "released" | "restrictedTo">>;
export const SampleRouteScope = createContext<RouteScope>({});

export function intersectSampleRouteScope(
  outer: RouteScope,
  inner?: RouteScope,
): Pick<RouteNavigation, "released" | "restrictedTo"> {
  const { released, restrictedTo } = outer;
  return {
    released:
      released && inner?.released
        ? new Set(
            [...released].filter((surface) => inner.released?.has(surface)),
          )
        : (released ?? inner?.released ?? everySurface),
    restrictedTo:
      restrictedTo && inner?.restrictedTo
        ? restrictedTo.filter((route) => inner.restrictedTo?.includes(route))
        : (restrictedTo ?? inner?.restrictedTo),
  };
}

export function packageRouteAddress(href: string, scope: RouteScope) {
  if (
    !href.startsWith("/") ||
    href.startsWith("//") ||
    href !== href.trim() ||
    href.includes("\\")
  )
    return;
  const target = URL.parse(href, sampleBases.web);
  if (!target) return;
  const match = matchRoute(target.pathname);
  return match && routeIsVisible(intersectSampleRouteScope(scope), match.id)
    ? { ...match, href: target.pathname + target.search + target.hash }
    : undefined;
}

export function sampleRouteAddress(
  base: string,
  href: string,
  scope: RouteScope,
) {
  if (
    !href ||
    href !== href.trim() ||
    href.startsWith("//") ||
    href.includes("\\") ||
    (!href.startsWith("/") && !URL.canParse(href))
  )
    return;
  const root = URL.parse(base || "/", sampleBases.web);
  if (
    !root ||
    !["http:", "https:"].includes(root.protocol) ||
    root.username ||
    root.password
  )
    return;
  const target = URL.parse(href, root);
  if (
    !target ||
    target.origin !== root.origin ||
    target.username ||
    target.password
  )
    return;
  const prefix = root.pathname.replace(/\/+$/u, "");
  const based =
    prefix &&
    (target.pathname === prefix || target.pathname.startsWith(prefix + "/"));
  if (prefix && URL.canParse(href) && !based) return;
  const path = based
    ? target.pathname.slice(prefix.length) || "/"
    : target.pathname;
  return packageRouteAddress(path + target.search + target.hash, scope);
}

export function sampleNavigationAddress(
  base: string,
  href: string,
  scope: RouteScope,
) {
  return packageRouteAddress(href, {})
    ? packageRouteAddress(href, scope)
    : sampleRouteAddress(base, href, scope);
}

export function sampleStoryWebBase(base: string) {
  return new URL(base || "/", sampleBases.web).href.replace(/\/+$/u, "");
}

const sampleDestinations: ReadonlySet<RouteId> = new Set([
  "start",
  "sign_in",
  "home",
  "inbox",
  "feed",
  "my_agents",
  "agent",
  "settings",
  "settings_profile",
  "settings_appearance",
  "settings_security",
  "settings_notifications",
  "settings_tokens",
  "namespace",
  "namespace_settings",
  "members",
  "member",
  "space",
  "goals",
  "goal",
  "goal_history",
  "goal_live",
  "goal_check_file",
  "tasks",
  "task",
  "task_live",
  "knowledge",
  "knowledge_link",
  "files",
  "file",
  "space_feed",
  "space_members",
  "space_settings",
]);

export function isSampleDestination(route: RouteId) {
  return sampleDestinations.has(route);
}

export function admittedSampleDestination(
  href: string | undefined,
  scope: RouteScope,
  origin?: DestinationOrigin,
) {
  const target = href && packageRouteAddress(href, scope);
  if (!target || !isSampleDestination(target.id)) return;
  if (target.id !== "knowledge_link")
    return { ...target, canonical: target.href };
  const { session, signedIn, access } = origin ?? {};
  const reader =
    session && signedIn ? currentStoryReader(session, signedIn) : signedIn;
  const actor = reader?.access.id ?? access?.id ?? world.me.personal;
  const canonical = sampleKnowledgeAlias(
    target.params.token,
    (space) => {
      if (
        session &&
        !(reader
          ? storySpaceMembership(session, reader, space)
          : mayReadSpace(session, space, actor))
      )
        return;
      return (
        session?.readKnowledge(`${actor}:${space}`) ?? spaceKnowledgeRoot(space)
      );
    },
    session?.knowledgeAliasOwner,
  );
  if (canonical && packageRouteAddress(canonical, scope))
    return { ...target, canonical };
}

type VisitHop = { id: string; href: string; scope?: RouteScope };

type SearchVisit = {
  documentId: string;
  owner: string;
  source?: string;
  hops: readonly VisitHop[];
};

type DestinationHistory = {
  sampleDestination?: string;
  sampleSearch?: SearchVisit;
};

function destinationHistory() {
  return history.state as DestinationHistory | null;
}

const documentId = Math.random().toString(36).slice(2);
const listeners = new Set<() => void>();
const emptyHops: readonly VisitHop[] = [];
let currentHops = emptyHops;
let nextHop = 0;

export function publishStoryHistory() {
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  if (!listeners.size) window.addEventListener("popstate", publishStoryHistory);
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
    if (!listeners.size)
      window.removeEventListener("popstate", publishStoryHistory);
  };
}

function currentVisit(): SearchVisit | undefined {
  const visit = destinationHistory()?.sampleSearch;
  return visit?.documentId === documentId ? visit : undefined;
}

export const SampleFrameReplaced = createContext(false);

export function hasStoryVisits() {
  return Boolean(currentVisit());
}

function storyVisits(owner: string) {
  const visit = currentVisit();
  if (visit?.owner !== owner) return emptyHops;
  const { hops } = visit;
  if (
    hops.length !== currentHops.length ||
    hops.some((hop, index) => {
      const cached = currentHops[index];
      return hop.id !== cached?.id || hop.href !== cached.href;
    })
  )
    currentHops = hops;
  return currentHops;
}

export function useStoryVisits(owner: string) {
  return useSyncExternalStore(subscribe, () => storyVisits(owner));
}

export function changeStoryVisit(
  owner: string,
  href: string,
  options: { retain: boolean; replace?: boolean; scope?: RouteScope },
  onOpen?: (id: string) => void,
) {
  const previous = currentVisit();
  const hops = previous?.owner === owner ? previous.hops : [];
  const active = hops.at(-1);
  if (active?.href === href) return;
  const append = options.retain && !options.replace;
  const id = append || !active ? String(++nextHop) : active.id;
  const hop = { id, href, scope: options.scope };
  const entry = {
    ...destinationHistory(),
    sampleSearch: {
      documentId,
      owner,
      source: sourceStoryDestination(),
      hops: append ? [...hops, hop] : [...hops.slice(0, -1), hop],
    },
  };
  onOpen?.(id);
  if (options.replace) history.replaceState(entry, "");
  else history.pushState(entry, "");
  publishStoryHistory();
}

export function followSampleLink(
  event: MouseEvent<HTMLDivElement>,
  follow: (href: string, link: HTMLAnchorElement) => boolean,
  includeAbsolute = false,
) {
  if (
    event.defaultPrevented ||
    event.button !== 0 ||
    event.metaKey ||
    event.ctrlKey ||
    event.shiftKey ||
    event.altKey ||
    !(event.target instanceof Element)
  )
    return;
  const anchor = event.target.closest<HTMLAnchorElement>(
    "a[href]:not([target]):not([download])",
  );
  const href = anchor?.getAttribute("href");
  if (
    !anchor ||
    !href ||
    href.startsWith("//") ||
    (!href.startsWith("/") && !(includeAbsolute && URL.canParse(href))) ||
    !follow(href, anchor)
  )
    return;
  event.preventDefault();
}

export function subscribeStoryHistory(listener: () => void) {
  return subscribe(listener);
}

export function sourceStoryDestination() {
  const visit = currentVisit();
  return visit?.source ?? destinationHistory()?.sampleDestination;
}

export function sourceStoryAddress() {
  const href = sourceStoryDestination();
  return href?.startsWith("/") && !href.startsWith("//") ? href : undefined;
}

export type DestinationOrigin = {
  session?: StorySession;
  signedIn?: SignedInStoryReader;
  access?: SpaceAccess;
  phone?: boolean;
};

export type DestinationFrame = Pick<
  AppFrameProps,
  "released" | "restrictedTo" | "viewer" | "namespace" | "spaceId"
>;

export const RetainSampleRecord = createContext<
  | ((
      href: string,
      frame?: DestinationFrame,
      origin?: DestinationOrigin,
    ) => void)
  | undefined
>(undefined);

export function inDestinationNamespace(
  href: string,
  namespace: string | undefined,
) {
  const url = new URL(href, location.origin);
  const [, area = ""] = url.pathname.split("/");
  if (
    namespace &&
    namespace !== "rowanfield" &&
    ["", "home", "inbox", "feed", "agents", "settings"].includes(area) &&
    !url.searchParams.has("namespace")
  )
    url.searchParams.set("namespace", namespace);
  return url.pathname + url.search + url.hash;
}

export function useSampleDestination<Screen extends string = never>() {
  const owner = useId();
  const base = useContext(FrameWebBase);
  const scope = useContext(SampleRouteScope);
  const retain = useContext(RetainSampleRecord);
  const [addressed] = useState(
    () => !retain && !hasStoryVisits() && Boolean(sourceStoryAddress()),
  );
  const address = useSyncExternalStore(subscribe, () =>
    addressed ? sourceStoryAddress() : undefined,
  );
  const visits = useStoryVisits(owner);
  const [screen, openScreen] = useState<Screen>();

  function open(
    href: string,
    frame?: DestinationFrame,
    origin?: DestinationOrigin,
  ) {
    const activeScope = intersectSampleRouteScope(scope, frame);
    const target = admittedSampleDestination(href, activeScope, origin);
    if (!target) return;
    if (retain) {
      retain(target.href, frame && { ...frame, ...activeScope }, origin);
      return;
    }
    const namespace =
      frame &&
      (
        packageRouteAddress(frame.namespace.href, {}) ??
        sampleRouteAddress(base, frame.namespace.href, {})
      )?.params.namespace;
    changeStoryVisit(owner, inDestinationNamespace(target.href, namespace), {
      retain: true,
      scope: activeScope,
    });
  }

  function active(frame: DestinationFrame, origin?: DestinationOrigin) {
    if (retain) return false;
    const currentScope = intersectSampleRouteScope(scope, frame);
    return Boolean(
      admittedSampleDestination(address, currentScope, origin) ||
      visits.some(({ href, scope }) =>
        admittedSampleDestination(
          href,
          intersectSampleRouteScope(currentScope, scope),
          origin,
        ),
      ),
    );
  }

  function render(frame: DestinationFrame, origin?: DestinationOrigin) {
    if (!active(frame, origin)) return;
    return (
      <Suspense>
        <Destination
          owner={owner}
          address={address}
          frame={frame}
          origin={origin}
        />
      </Suspense>
    );
  }

  return {
    open,
    render,
    active,
    screen,
    openScreen,
  };
}
