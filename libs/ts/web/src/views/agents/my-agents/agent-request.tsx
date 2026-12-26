"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Link } from "@lorebay/ui/link";
import { useContext, type MouseEvent } from "react";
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
  if (request.kind === "Approval") return request;
}

export function AgentFocusedRequest({
  request,
  navigation,
  phone,
}: {
  request: Request;
  navigation: RouteNavigation;
  phone: boolean;
}) {
  const t = useTranslations();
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
  if (!focus) return null;
  const follow = (event: MouseEvent) => {
    followRouteLink(event, focus, navigation.onNavigate);
  };
  return phone ? (
    <Button
      size="touch"
      variant="primary"
      render={<a href={focus} />}
      onClick={follow}
    >
      {t("web.agents.myAgents.openRequest")}
    </Button>
  ) : (
    <Link href={focus} onClick={follow}>
      {t("web.agents.myAgents.openRequest")}
    </Link>
  );
}
