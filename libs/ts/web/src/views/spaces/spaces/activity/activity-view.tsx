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
  type FeedViewProps,
} from "../../../catch-up/catch-up/feed/feed-view";

type ActivityDay = Omit<FeedDay, "cards"> & {
  cards: readonly (FeedItem & { spaceId: string })[];
};

export type ActivityViewProps = Omit<
  FeedViewProps,
  | "scope"
  | "backLabel"
  | "backHref"
  | "onBack"
  | "days"
  | "earlierDays"
  | "hidePhoneTitle"
> & {
  space: string;
  spaceId: string;
  namespace: string;
  spaceSlug: string;
  days: readonly ActivityDay[];
  earlierDays: readonly ActivityDay[];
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
  return (
    <FeedView
      key={`${namespace}:${spaceId}`}
      {...props}
      navigation={scopedNavigation}
      webBase={base}
      state={allowed ? props.state : "no-access"}
      scope={space}
      hidePhoneTitle={props.phone}
      days={daysInSpace(props.days)}
      earlierDays={daysInSpace(props.earlierDays)}
      backLabel={t("web.spaces.activity.backToSpaces")}
      backHref={backHref}
    />
  );
}
