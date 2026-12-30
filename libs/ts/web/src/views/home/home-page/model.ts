import type { Request } from "../../spaces/requests/request";
import { matchRoute, type RouteId } from "../../../routes";
import {
  allowedRouteHref,
  basedRouteHref,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import type { WidgetRequest } from "@lorebay/ui/widget-content";
import type { ReactNode } from "react";
import type { WidgetKind } from "./catalog";
import type { LayoutItem } from "./edit";
import type { HomeContributor, HomeSpace } from "@lorebay/ui/widget-content";
import { requestHref } from "../../spaces/requests/request";

export {
  homeChangeKinds as changeKinds,
  type HomeGoalChange,
} from "@lorebay/ui/since-you-looked";

export {
  healthWords,
  type HomeAgent,
  type HomeChange,
  type HomeContributor,
  type HomeGoal,
  type HomeSpace,
  type OpenRecord,
} from "@lorebay/ui/widget-content";

export { requestHref };

/** By agent ID, as two agents can share a name. */
export function agentEntry(
  contributors: Readonly<Record<string, HomeContributor>>,
  agentId: string | undefined,
) {
  return agentId === undefined ? undefined : contributors[agentId];
}
export type HomeLayout = {
  id: string;
  items: readonly LayoutItem[];
  /** Saved pin IDs in order, including pins the reader cannot open. */
  pinIds?: readonly string[];
  revision?: number;
  trackTemplate?: "first" | "setup";
};
export type HomePanel = "gallery" | "templates" | null;
export const homeWidgetLimit = 50;

export type HomeActionScope = Readonly<{
  namespaceId: string;
  namespace?: string;
}>;

/** False refuses the change and leaves the caller's current value in place. */
type HomeAction<Args extends unknown[]> =
  | ((...args: Args) => void | Promise<void>)
  | ((...args: Args) => boolean | Promise<boolean>);

type HomeDraftChange<Value> =
  ((proposal: Value) => void) | ((proposal: Value) => boolean);

type HomeLayoutConfirmation = {
  /** The authoritative layout returned for this write. */
  current: HomeLayout;
};

/** Returns false on refusal, or supplies this write’s confirmed layout. */
export type HomeLayoutChange =
  | ((layout: HomeLayout, scope: HomeActionScope) => void | Promise<void>)
  | ((
      layout: HomeLayout,
      scope: HomeActionScope,
    ) =>
      | boolean
      | HomeLayoutConfirmation
      | Promise<boolean | HomeLayoutConfirmation>);

export type HomeEdit = {
  layout: HomeLayout;
  panel: HomePanel;
  /** Every widget the save would write, drawn or not, for the gallery's limit. */
  itemCount?: number;
  /** Return true to accept these exact items before the controlled layout renders. */
  onItemsChange: HomeDraftChange<LayoutItem[]>;
  /** Return true to accept this exact order before the controlled layout renders. */
  onPinOrderChange?: HomeDraftChange<readonly string[]>;
  onSave: HomeLayoutChange;
  /** Set after a refused Save once both the current layout and the draft contain the refreshed layout. */
  layoutChanged?: boolean;
  /** Shown when an instant save fails; paired with `onRetrySave`. */
  saveError?: string;
  onRetrySave?: () => void;
  onCancel: () => void;
  /** Resets the draft widgets to the template, keeping the draft's pin order. */
  onReset: (draft: HomeLayout) => void;
  onPanelChange: (panel: HomePanel) => void;
  onAdd: (kind: string, spaceId?: string) => boolean;
};

export type HomeWidgetStatus =
  { state: "ready" | "loading" | "failed" } | { state: "stale"; age: string };
export type HomeState = "ready" | "loading" | "failed" | "stale";
export type HomeMode =
  | "ready"
  | "offline"
  | "loading"
  | "no-space"
  | "personal"
  | "unknown"
  | "no-access";
export type HomeReceipt = { text: string } & (
  | { id?: string; onUndo?: undefined }
  | {
      /** Stable across projections of the same accepted action in this namespace. */
      id: string;
      onUndo: HomeAction<[scope: HomeActionScope]>;
    }
);

export function linkedRequests(requests: readonly Request[]) {
  return requests.flatMap((request) => {
    const href = requestHref(request);
    return href ? [{ ...request, target: { ...request.target, href } }] : [];
  }) satisfies readonly WidgetRequest[];
}

export type HomeQueue = {
  requests: readonly Request[];
  /** Server-reported total across the selection (may exceed the first page length). */
  total?: number;
  pending?: ReadonlySet<string>;
  receipts?: Readonly<Record<string, HomeReceipt>>;
  latestReceipt?: HomeReceipt;
  openReview?: (request: Request) => void;
  onAnswer?: HomeAction<
    [
      request: Request,
      label: string,
      held: boolean,
      optionId: string | undefined,
      scope: HomeActionScope,
    ]
  >;
};

export type HomeFocus =
  | {
      kind: WidgetKind;
      itemId?: string;
      scopes?: readonly string[];
      subjectSpaceId?: string;
    }
  | { title: string; detail?: string; href?: string }
  | { request: Request; trail?: ReactNode };

export function homeSpaceHref(
  base: string,
  navigation: RouteNavigation,
  space: HomeSpace,
  route: RouteId,
  extras?: Readonly<Record<string, string>>,
  search = "",
) {
  const path = URL.parse(space.href, "https://lorebay.example.com")?.pathname;
  const segments = path?.split("/").filter(Boolean);
  if (!segments || segments.length < 2) return;
  const source = matchRoute("/" + segments.slice(-2).join("/"));
  if (
    source?.id !== "space" ||
    source.params.namespace !== navigation.namespace
  )
    return;
  const href = basedRouteHref(base, route, { ...source.params, ...extras });
  return allowedRouteHref(base, navigation, href && href + search, route, {
    spaceId: space.id,
  });
}
