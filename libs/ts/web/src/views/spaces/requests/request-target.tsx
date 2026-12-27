"use client";

import { useTranslations } from "#translator";
import { ObjectRef } from "@lorebay/ui/object-ref";
import { useContext } from "react";
import { FrameWebBase } from "../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import { shownTarget, type Target } from "./request";

export function requestTargetHref(
  base: string,
  navigation: RouteNavigation,
  target: Target,
) {
  const shown = shownTarget(target);
  if (!shown) return undefined;
  const { section, objectKey, spaceId, href } = shown;
  if (section === "knowledge")
    return allowedRouteHref(base, navigation, href, ["knowledge", "request"], {
      spaceId,
    });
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
  const t = useTranslations();
  const base = useContext(FrameWebBase);
  if (!shownTarget(target)) return null;
  const href = requestTargetHref(base, navigation, target);
  return href ? (
    <ObjectRef
      variant="key"
      objectKey={target.objectKey}
      title={target.title}
      href={href}
      onClick={(event) => {
        followRouteLink(event, href, navigation.onNavigate);
      }}
    />
  ) : (
    t("web.requests.target.plain", {
      hasKey: target.objectKey ? "yes" : "no",
      key: target.objectKey ?? "",
      hasTitle: target.title ? "yes" : "no",
      title: target.title,
    })
  );
}
