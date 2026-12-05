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
import type { AppFrameProps } from "../shell/app-frame";
import type { SignedInStoryReader, StorySession } from "./space-story-route";
import type { SpaceAccess } from "./space-access";

const Destination = lazy(() => import("./sample-destination-view"));

export const SampleRoute = createContext<
  ((href: string, replace?: boolean) => void) | undefined
>(undefined);

export const SampleRouteRoot = createContext<
  ((href: string, replace?: boolean) => void) | undefined
>(undefined);

type VisitHop = { id: string; href: string };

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
  options: { retain: boolean; replace?: boolean },
  onOpen?: (id: string) => void,
) {
  const previous = currentVisit();
  const hops = previous?.owner === owner ? previous.hops : [];
  const active = hops.at(-1);
  if (active?.href === href) return;
  const append = options.retain && !options.replace;
  const id = append || !active ? String(++nextHop) : active.id;
  const hop = { id, href };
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
    'a[href^="/"]:not([target]):not([download])',
  );
  const href = anchor?.getAttribute("href");
  if (!anchor || !href || href.startsWith("//") || !follow(href, anchor))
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
  "released" | "viewer" | "namespace" | "spaceId"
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
  const retain = useContext(RetainSampleRecord);
  const [addressed] = useState(
    () => !retain && !hasStoryVisits() && Boolean(sourceStoryAddress()),
  );
  const [opened, setOpened] = useState(false);
  const address = useSyncExternalStore(subscribe, () =>
    addressed ? sourceStoryAddress() : undefined,
  );
  const active = useSyncExternalStore(
    subscribe,
    () => currentVisit()?.owner === owner,
  );
  const [screen, openScreen] = useState<Screen>();

  function open(
    href: string,
    frame?: DestinationFrame,
    origin?: DestinationOrigin,
  ) {
    if (retain) {
      retain(href, frame, origin);
      return;
    }
    setOpened(true);
    changeStoryVisit(
      owner,
      inDestinationNamespace(href, frame?.namespace.href.split("/")[1]),
      { retain: true },
    );
  }

  function render(frame: DestinationFrame, origin?: DestinationOrigin) {
    if (retain || (!opened && !active && !address)) return;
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
    active: !retain && (active || Boolean(address)),
    screen,
    openScreen,
  };
}
