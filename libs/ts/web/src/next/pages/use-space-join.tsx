"use client";

import {
  createToaster,
  LongToastDuration,
  ToastRegion,
} from "@lorebay/ui/toast";
import { useContext, useEffect, useState } from "react";
import { useTranslations } from "#translator";

import { OverlayPresence } from "../../shell/overlay-presence";
import { useAppNavigate } from "../../shell/navigation";
import {
  basedRouteHref,
  connectToolAddress,
  routeIsVisible,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { JoinFlow } from "../../views/agents/join-prompt/join-view";
import type { AgentMemberSpace } from "./agents-data";
import { useJoinControl, type ConnectCheck } from "./use-join-control";

/** A space's join prompt over the page; `aside` draws it once `open` is called. */
export function useSpaceJoin({
  namespace,
  space,
  webBase,
  check,
  navigation,
  phone,
}: {
  namespace: { id: string; slug: string; name: string };
  space: AgentMemberSpace;
  webBase: string;
  check: ConnectCheck;
  navigation: RouteNavigation;
  phone: boolean;
}) {
  const t = useTranslations();
  const appNavigate = useAppNavigate();
  const duration = useContext(LongToastDuration);
  const [toaster] = useState(() => createToaster({ duration }));
  useEffect(
    () => () => {
      toaster.dismiss();
    },
    [toaster],
  );
  const [stepsOpen, setStepsOpen] = useState(false);
  const { joinFlow, open } = useJoinControl({
    namespace,
    memberSpaces: [space],
    webBase,
    flowOpen: stepsOpen,
    check,
    onReceipt: (message) => {
      toaster(message(t));
    },
  });
  const flow =
    stepsOpen && joinFlow
      ? {
          ...joinFlow,
          // Only the card, which this page doesn't draw, calls it.
          onConnect: () => undefined,
          namespace: namespace.name,
          phone,
          offline: false,
          released: navigation.released,
          navigation,
          onClose: () => {
            setStepsOpen(false);
          },
        }
      : undefined;

  return {
    open: () => {
      const navigate = navigation.onNavigate ?? appNavigate;
      if (routeIsVisible(navigation, "my_agents")) {
        const agentsHref = basedRouteHref(webBase, "my_agents");
        if (agentsHref) {
          navigate(connectToolAddress(agentsHref, namespace.slug, space.id));
          return;
        }
      }
      open("prompt", space.id);
      setStepsOpen(true);
    },
    aside: (
      <>
        <OverlayPresence selection={flow}>
          {(steps, lifecycle) => (
            <JoinFlow {...steps} overlay lifecycle={lifecycle} />
          )}
        </OverlayPresence>
        <ToastRegion toaster={toaster} maxVisible={1} />
      </>
    ),
  };
}
