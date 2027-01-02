"use client";

import {
  createToaster,
  LongToastDuration,
  Toast,
  ToastAction,
  ToastClose,
  ToastProgress,
  ToastRegion,
  ToastTitle,
} from "@lorebay/ui/toast";
import type { Translate } from "@lorebay/ui/messages";
import {
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useTranslations } from "#translator";

import { joinPromptTool } from "../../api/space-settings";
import { FrameOfflineRetry } from "../../shell/offline-retry";
import { joinToolCatalog, joinToolLabel } from "./join-tools";
import type { SpaceLayoutAnswer } from "../../api/layouts";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import { OverlayPresence } from "../../shell/overlay-presence";
import {
  basedRouteHref,
  connectToolAddress,
  routeIsVisible,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { JoinFlow } from "../../views/agents/join-prompt/join-view";
import { dismissFailed } from "../../views/spaces/spaces/space-overview/model";
import type { SpaceOverviewViewProps } from "../../views/spaces/spaces/space-overview/space-overview-view";
import { hideSetupCardAction } from "../actions/space-layout";
import { networkResult } from "./network-result";
import type { OverviewClientProps } from "./overview-client";
import { useJoinControl } from "./use-join-control";
import { useReadOnReturn } from "./use-read-on-return";
import css from "./use-setup-card.module.css";

function LiveToastMessage({ render }: { render: (t: Translate) => ReactNode }) {
  const t = useTranslations();
  return render(t);
}

/** The Overview's first steps, with the connect steps and messages that outlive it. */
export function useSetupCard(
  {
    layout,
    namespaceId,
    namespaceName,
    personalNamespace,
    space,
    webBase,
    connectCheck,
    initialJoin,
    navigation: { namespace: namespaceSlug },
  }: OverviewClientProps,
  navigation: RouteNavigation,
  phone: boolean,
) {
  const t = useTranslations();
  const offline = useContext(FrameOfflineRetry) !== null;
  const restoreFocus = useRef(false);
  const longToastDuration = useContext(LongToastDuration);
  const [toaster] = useState(() =>
    createToaster({ duration: longToastDuration }),
  );
  // A write can answer after the reader has left, when its message and reread would hit the next page.
  const left = useRef(false);
  useEffect(() => {
    left.current = false;
    return () => {
      left.current = true;
      toaster.dismiss();
    };
  }, [toaster]);
  // The last write's answer stands only until the page reads a newer layout.
  const [written, setWritten] = useState<{
    over: SpaceLayoutAnswer;
    card: SpaceLayoutAnswer["setup_card"];
  }>();
  const card = written?.over === layout ? written.card : layout.setup_card;
  const [writing, setWriting] = useState(false);
  const refresh = useAppRefresh();
  // A ref, so that a second press in the same frame already meets a running write.
  const inFlight = useRef(false);
  // Undo is pressed on a toast that an earlier render made.
  const latest = useRef(layout);
  useEffect(() => {
    latest.current = layout;
  }, [layout]);

  const say = useCallback(
    (
      message: ReactNode | ((translate: Translate) => ReactNode),
      undo?: () => void,
    ) => {
      if (left.current) return;
      toaster.dismiss();
      toaster(
        typeof message === "function" ? (
          <LiveToastMessage render={message} />
        ) : (
          message
        ),
        {
          duration: longToastDuration,
          ...(undo && {
            action: {
              label: t("web.spaceOverview.setupCard.undo"),
              onAction: undo,
            },
          }),
        },
      );
    },
    [longToastDuration, t, toaster],
  );

  async function write(forEveryone: boolean, hidden: boolean) {
    if (inFlight.current) return;
    inFlight.current = true;
    const undo = () => void write(forEveryone, false);
    const unanswered = (translate: Translate) =>
      !hidden
        ? translate("web.spaceOverview.setupCard.showFailed")
        : forEveryone
          ? dismissFailed(translate)
          : translate("web.spaceOverview.setupCard.hideFailed");
    setWriting(true);
    let result;
    try {
      result = await networkResult(() =>
        hideSetupCardAction({
          namespace: namespaceId,
          space: space.id,
          for_everyone: forEveryone,
          hidden,
          idempotencyKey: newIdempotencyKey(),
        }),
      );
    } catch (error) {
      say(unanswered, hidden ? undefined : undo);
      throw error;
    } finally {
      inFlight.current = false;
      setWriting(false);
    }
    if (left.current) return;
    if (!result.ok) {
      say(
        (translate) => refusalText(translate, result) ?? unanswered(translate),
        hidden ? undefined : undo,
      );
      return;
    }
    // A read may have landed during the write, so the answer stands over the newest one.
    restoreFocus.current = !hidden && Boolean(result.value);
    setWritten({ over: latest.current, card: result.value });
    refresh();
    // A Viewer's write answers no card.
    if (!hidden || !result.value) return;
    if (forEveryone) {
      if (result.value.dismissed)
        say(
          (translate) =>
            translate.rich("web.spaceOverview.setupCard.dismissed", {
              space: space.name,
              v: (chunks) => <bdi>{chunks}</bdi>,
            }),
          undo,
        );
      return;
    }
    // News of a joined agent outranks this.
    if (
      result.value.hidden &&
      !result.value.dismissed &&
      !latest.current.setup_card?.agent?.here
    )
      say((translate) => translate("web.spaceOverview.setupCard.hidden"), undo);
  }

  const [stepsOpen, setStepsOpen] = useState(false);
  const opener = useRef<Element>(null);
  // The steps can outlast the button that opened them, and the card itself.
  function returnFromSteps() {
    const pressed = opener.current;
    // Safari leaves focus on the body when a button is clicked.
    if (pressed instanceof HTMLButtonElement && pressed.isConnected)
      return pressed;
    return (
      document.querySelector<HTMLElement>(
        '[data-setup-card] [aria-current="step"] button',
      ) ?? document.querySelector<HTMLElement>("[data-overview-root]")
    );
  }
  const { join, joinFlow, open } = useJoinControl({
    namespace: { id: namespaceId, slug: namespaceSlug, name: namespaceName },
    memberSpaces: [
      { id: space.id, slug: space.slug, name: space.name, role: space.role },
    ],
    initialJoin,
    initialView: "connect",
    webBase,
    flowOpen: stepsOpen,
    check: connectCheck,
    onReceipt: say,
  });

  // A failed join read leaves no steps to offer, so no card either.
  const shown =
    card && !card.hidden && !card.dismissed && !card.agent?.here
      ? join
      : undefined;
  const drawn = shown !== undefined;
  const joined = card?.agent?.here ? card.agent.name : undefined;
  const drawnBefore = useRef(false);
  useEffect(() => {
    if (drawnBefore.current && joined !== undefined)
      say((translate) =>
        translate.rich("web.spaceOverview.setupCard.joined", {
          agent: joined,
          space: space.name,
          aName: (chunks) => <bdi>{chunks}</bdi>,
          sName: (chunks) => <bdi>{chunks}</bdi>,
        }),
      );
    drawnBefore.current = drawn;
  }, [drawn, joined, say, space.name, t]);

  useReadOnReturn(drawn, refresh);

  const needed = personalNamespace || Boolean(card?.agent && !card.agent.here);
  const setup: SpaceOverviewViewProps["setup"] = shown && {
    data: {
      tool:
        shown.connectedTool && shown.connectedToolCode !== "other"
          ? shown.connectedTool
          : t("web.spaceOverview.setupCard.yourTool"),
      space: space.name,
      agent: card?.agent?.name ?? t("web.spaceOverview.setupCard.yourAgent"),
    },
    step: !needed
      ? ("optional" as const)
      : shown.connected
        ? ("join" as const)
        : ("connect" as const),
    connected: shown.connected,
    joinPrompt: shown.target.prompt,
    loading: shown.loading,
    loadingLabel: shown.loadingLabel,
    error: shown.error,
    retryLabel: shown.retryLabel,
    onRetry: shown.onRetry,
    tools: joinToolCatalog.map(({ code }) => ({
      id: code,
      label: joinToolLabel(code, t),
    })),
    onSelectTool: (id) => {
      const tool = joinPromptTool.safeParse(id);
      if (!tool.success || offline) return;
      if (routeIsVisible(navigation, "my_agents") && navigation.onNavigate) {
        const agentsHref = basedRouteHref(webBase, "my_agents");
        if (agentsHref) {
          navigation.onNavigate(
            connectToolAddress(
              agentsHref,
              namespaceSlug,
              shown.target.id,
              tool.data,
            ),
          );
          return;
        }
      }
      opener.current = document.activeElement;
      open("connect", shown.target.id, tool.data);
      setStepsOpen(true);
    },
    onHide: () => void write(false, true),
    hiding: writing,
    menuRef: (node) => {
      if (node && restoreFocus.current) {
        restoreFocus.current = false;
        node.focus({ preventScroll: true });
      }
    },
  };

  // The steps don't hang on the card, so they stay open after it goes.
  const flow =
    stepsOpen && joinFlow
      ? {
          ...join,
          ...joinFlow,
          onConnect: join?.onConnect ?? (() => undefined),
          namespace: namespaceName,
          phone,
          offline,
          released: navigation.released,
          navigation,
          onClose: () => {
            setStepsOpen(false);
          },
        }
      : undefined;

  const aside = (
    <>
      <OverlayPresence selection={flow}>
        {(steps, lifecycle) => (
          <JoinFlow
            {...steps}
            overlay
            lifecycle={lifecycle}
            focusReturn={returnFromSteps}
          />
        )}
      </OverlayPresence>
      <ToastRegion toaster={toaster} maxVisible={1} className={css.region}>
        {(item) => (
          <Toast>
            <ToastTitle />
            {item.action && (
              <ToastAction>{t("web.spaceOverview.setupCard.undo")}</ToastAction>
            )}
            {item.dismissible !== false && (
              <ToastClose
                aria-label={t("web.spaceOverview.setupCard.dismiss")}
              />
            )}
            <ToastProgress />
          </Toast>
        )}
      </ToastRegion>
    </>
  );

  return { setup, dismiss: () => void write(true, true), say, aside };
}
