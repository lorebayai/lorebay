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
import type { HomeSpace } from "@lorebay/ui/widget-content";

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
export { requestHref } from "../../spaces/requests/request";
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
export type HomeAction<Args extends unknown[]> =
  | ((...args: Args) => void | Promise<void>)
  | ((...args: Args) => boolean | Promise<boolean>);

export type HomeEdit = {
  layout: HomeLayout;
  panel: HomePanel;
  onItemsChange: (items: LayoutItem[]) => void;
  onPinOrderChange?: (pinIds: readonly string[]) => void;
  onSave: HomeAction<[layout: HomeLayout, scope: HomeActionScope]>;
  /** Set after a refused Save once both the current layout and the draft contain the refreshed layout. */
  layoutChanged?: boolean;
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
export type HomeReceipt = {
  text: string;
  onUndo?: HomeAction<[scope: HomeActionScope]>;
};

export function linkedRequests(requests: readonly Request[]) {
  return requests.flatMap((request) =>
    request.target.href
      ? [
          {
            ...request,
            target: { ...request.target, href: request.target.href },
          },
        ]
      : [],
  ) satisfies readonly WidgetRequest[];
}

export type HomeQueue = {
  requests: readonly Request[];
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
