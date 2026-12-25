"use client";

import { useTranslations } from "#translator";
import { useContext } from "react";
import { routePath } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  routeIsVisible,
} from "../../../../shell/route-navigation";
import {
  FeedView,
  type FeedDay,
  type FeedItem,
  type FeedRecord,
  type FeedViewProps,
} from "../../../catch-up/catch-up/feed/feed-view";
import { requestTargetHref } from "../../requests/request-target";

type ActivityDay = Omit<FeedDay, "cards"> & {
  cards: readonly (FeedItem & { spaceId: string })[];
};

export type ActivityViewProps = Omit<
  FeedViewProps,
  | "scope"
  | "backLabel"
  | "backHref"
  | "onBack"
  | "spaces"
  | "days"
  | "earlierDays"
  | "selected"
> & {
  space: string;
  spaceId: string;
  namespace: string;
  spaceSlug: string;
  days: readonly ActivityDay[];
  earlierDays: readonly ActivityDay[];
  selected?: FeedRecord & { spaceId: string };
};

export function ActivityView({
  space,
  spaceId,
  spaceSlug,
  namespace,
  ...props
}: ActivityViewProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const base = props.webBase ?? inheritedBase;
  const { navigation } = props;
  if (
    !routeIsVisible(navigation, "space_feed") ||
    navigation.namespace !== namespace
  )
    return null;
  const params = { namespace, space: spaceSlug };
  const allowed = allowedRouteHref(
    base,
    navigation,
    routePath("space_feed", params),
    "space_feed",
    { spaceId, params },
  );
  const backHref = allowedRouteHref(
    base,
    navigation,
    routePath("namespace", { namespace }),
    "namespace",
    { params: { namespace } },
  );
  const scopedNavigation = {
    ...navigation,
    spaces: navigation.spaces?.filter(({ id }) => id === spaceId),
  };
  const daysInSpace = (days: readonly ActivityDay[]) =>
    days.flatMap(({ day, cards }) => {
      const scoped = cards.filter((card) => card.spaceId === spaceId);
      return scoped.length ? [{ day, cards: scoped }] : [];
    });
  const selected =
    props.selected?.spaceId === spaceId ? props.selected : undefined;
  const decision = selected?.decision;
  const decisionTarget =
    decision?.request.target.spaceId === spaceId
      ? requestTargetHref(base, scopedNavigation, decision.request.target)
      : undefined;
  return (
    <FeedView
      key={`${namespace}:${spaceId}`}
      {...props}
      navigation={scopedNavigation}
      webBase={base}
      state={allowed ? props.state : "no-access"}
      scope={space}
      days={daysInSpace(props.days)}
      earlierDays={daysInSpace(props.earlierDays)}
      selected={
        selected && {
          ...selected,
          decision: decisionTarget ? decision : undefined,
        }
      }
      backLabel={t("web.spaces.activity.backToSpaces")}
      backHref={backHref}
    />
  );
}
