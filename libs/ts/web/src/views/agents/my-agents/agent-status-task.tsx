"use client";

import { useTranslations } from "#translator";
import { Link } from "@lorebay/ui/link";
import { useContext, type ReactNode } from "react";

import { FrameWebBase } from "../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../shell/route-navigation";
import type { AgentStatusTask } from "./model";

function useTaskHref(
  task: AgentStatusTask | undefined,
  navigation: RouteNavigation,
) {
  const base = useContext(FrameWebBase);
  return (
    task &&
    allowedRouteHref(base, navigation, task.href, "task", {
      spaceId: task.spaceId,
      params: { key: task.key },
    })
  );
}

function StatusTaskLink({
  href,
  navigation,
  variant = "prose",
  children,
}: {
  href: string;
  navigation: RouteNavigation;
  variant?: "prose" | "inline";
  children: ReactNode;
}) {
  return (
    <Link
      variant={variant}
      href={href}
      onClick={(event) => {
        followRouteLink(event, href, navigation.onNavigate);
      }}
    >
      {children}
    </Link>
  );
}

export function useBlockedTaskLabel(
  task: AgentStatusTask | undefined,
  navigation: RouteNavigation,
) {
  const t = useTranslations();
  const href = useTaskHref(task, navigation);
  if (!task || !href) return;
  return (
    <span>
      {t.rich("web.agents.myAgents.statusBlockedByKey", {
        key: task.key,
        link: (key) => (
          <StatusTaskLink href={href} navigation={navigation}>
            <bdi>{key}</bdi>
          </StatusTaskLink>
        ),
      })}
    </span>
  );
}

export function FailedTaskLink({
  task,
  navigation,
  variant = "prose",
}: {
  task: AgentStatusTask & { title?: string };
  navigation: RouteNavigation;
  variant?: "prose" | "inline";
}) {
  const href = useTaskHref(task, navigation);
  const label = <bdi>{task.title ?? task.key}</bdi>;
  return href ? (
    <StatusTaskLink href={href} navigation={navigation} variant={variant}>
      {label}
    </StatusTaskLink>
  ) : (
    label
  );
}
