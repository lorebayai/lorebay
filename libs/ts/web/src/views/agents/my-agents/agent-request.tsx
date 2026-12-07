"use client";

import { Link } from "@lorebay/ui/link";
import { useContext } from "react";
import { isReleased } from "../../../capabilities";
import { FrameWebBase } from "../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import {
  needsStepUp,
  requestHref,
  type Request,
} from "../../spaces/requests/request";

export function inlineAgentRequest(request: Request) {
  if (needsStepUp(request)) return request;
  if (request.kind === "Question")
    return request.options ? request : { ...request, options: [] };
}

export function AgentFocusedRequest({
  request,
  navigation,
}: {
  request: Request;
  navigation: RouteNavigation;
}) {
  const base = useContext(FrameWebBase);
  const { target } = request;
  const route =
    target.section === "tasks"
      ? "task"
      : target.section === "goals"
        ? "goal"
        : "knowledge";
  const href =
    isReleased("focused_view", navigation.released) &&
    allowedRouteHref(base, navigation, target.href, route, {
      spaceId: target.spaceId,
      params:
        route !== "knowledge" && target.objectKey
          ? { key: target.objectKey }
          : undefined,
    });
  const focus =
    href && requestHref({ ...request, target: { ...target, href } });
  return focus ? (
    <Link
      href={focus}
      onClick={(event) => {
        followRouteLink(event, focus, navigation.onNavigate);
      }}
    >
      Open request
    </Link>
  ) : null;
}
