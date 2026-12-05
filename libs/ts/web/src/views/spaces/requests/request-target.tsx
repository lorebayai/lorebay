"use client";

import { Link } from "@lorebay/ui/link";
import { useContext } from "react";
import { FrameWebBase } from "../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import type { Target } from "./request";

export function requestTargetHref(
  base: string,
  navigation: RouteNavigation,
  target: Target,
) {
  const { section, objectKey, spaceId, href } = target;
  if (section === "knowledge")
    return allowedRouteHref(base, navigation, href, "knowledge", { spaceId });
  const record = section === "goals" ? "goal" : "task";
  return allowedRouteHref(
    base,
    navigation,
    href,
    objectKey ? record : [section, record],
    { spaceId, params: objectKey ? { key: objectKey } : undefined },
  );
}

export function RequestTarget({
  target,
  navigation,
}: {
  target: Target;
  navigation: RouteNavigation;
}) {
  const base = useContext(FrameWebBase);
  const href = requestTargetHref(base, navigation, target);
  const words = target.objectKey
    ? `${target.title} · ${target.objectKey}`
    : target.title;
  return href ? (
    <Link
      href={href}
      onClick={(event) => {
        followRouteLink(event, href, navigation.onNavigate);
      }}
    >
      {words}
    </Link>
  ) : (
    words
  );
}
