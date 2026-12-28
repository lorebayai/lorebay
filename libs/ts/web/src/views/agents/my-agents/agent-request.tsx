"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Link } from "@lorebay/ui/link";
import { useContext, type MouseEvent } from "react";
import { FrameWebBase } from "../../../shell/app-frame";
import {
  allowedRouteHref,
  basedRouteHref,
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
  phone,
}: {
  request: Request;
  navigation: RouteNavigation;
  phone: boolean;
}) {
  const t = useTranslations();
  const base = useContext(FrameWebBase);
  // The namespace's address finds any request and sends on to the page that draws its card.
  const address =
    navigation.namespace &&
    allowedRouteHref(
      base,
      navigation,
      basedRouteHref(base, "namespace", { namespace: navigation.namespace }),
      "namespace",
    );
  const focus =
    address &&
    requestHref({
      id: request.recordId ?? request.id,
      target: { ...request.target, href: address },
    });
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
