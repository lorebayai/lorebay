"use client";

import { createToaster, ToastRegion } from "@lorebay/ui/toast";
import { useCallback, useEffect, useRef, useState } from "react";

import type { SpaceLayoutAnswer } from "../../api/layouts";
import { newIdempotencyKey } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import { OverlayPresence } from "../../shell/overlay-presence";
import type { RouteNavigation } from "../../shell/route-navigation";
import { JoinFlow } from "../../views/agents/join-prompt/join-view";
import { hideSetupCardAction } from "../actions/space-layout";
import { joinToolLabel } from "./join-tools";
import { networkResult } from "./network-result";
import type { OverviewClientProps } from "./overview-client";
import { useJoinControl } from "./use-join-control";
import { useReadOnReturn } from "./use-read-on-return";
import css from "./use-setup-card.module.css";

const hiddenMessage = "Get started is hidden.";

/** The Overview's Get started card, with the connect steps and messages that outlive it. */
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
    setupCardLine,
    navigation: { namespace: namespaceSlug },
  }: OverviewClientProps,
  navigation: RouteNavigation,
  phone: boolean,
) {
  const [toaster] = useState(() => createToaster({ duration: 10_000 }));
  // The last write's answer stands only until the page reads a newer layout.
  const [written, setWritten] = useState<{
    over: SpaceLayoutAnswer;
    card: SpaceLayoutAnswer["setup_card"];
  }>();
  const card = written?.over === layout ? written.card : layout.setup_card;
  const [writing, setWriting] = useState(false);
  // A ref, so that a second press in the same frame already meets a running write.
  const inFlight = useRef(false);
  // Undo is pressed on a toast that an earlier render made.
  const latest = useRef(layout);
  useEffect(() => {
    latest.current = layout;
  }, [layout]);

  const say = useCallback(
    (message: string, undo?: () => void) => {
      toaster.dismiss();
      toaster(message, undo && { action: { label: "Undo", onAction: undo } });
    },
    [toaster],
  );

  async function write(hidden: boolean) {
    if (inFlight.current) return;
    inFlight.current = true;
    const over = latest.current;
    const undo = () => void write(false);
    const unanswered = hidden
      ? "Couldn't hide Get started. Try again."
      : hiddenMessage;
    setWriting(true);
    let result;
    try {
      result = await networkResult(() =>
        hideSetupCardAction({
          namespace: namespaceId,
          space: space.id,
          for_everyone: false,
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
    if (!result.ok) {
      say(result.detail ?? unanswered, hidden ? undefined : undo);
      return;
    }
    setWritten({ over, card: result.value });
    if (hidden) say(hiddenMessage, undo);
  }

  const [stepsOpen, setStepsOpen] = useState(false);
  const { join, joinFlow, open } = useJoinControl({
    namespace: { slug: namespaceSlug, name: namespaceName },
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
      say(`${joined} joined ${space.name}.`);
    drawnBefore.current = drawn;
  }, [drawn, joined, say, space.name]);

  const refresh = useAppRefresh();
  useReadOnReturn(drawn, refresh);

  const needed = personalNamespace || Boolean(card?.agent && !card.agent.here);
  const setup = shown && {
    data: {
      tool:
        shown.connectedTool && shown.connectedTool !== joinToolLabel("other")
          ? shown.connectedTool
          : "your tool",
      space: space.name,
      agent: card?.agent?.name ?? "Your agent",
    },
    step: !needed
      ? ("optional" as const)
      : shown.connected
        ? ("join" as const)
        : ("connect" as const),
    connected: shown.connected,
    joinPrompt: shown.target.prompt,
    setupCardLine,
    onConnect: () => {
      open("connect");
      setStepsOpen(true);
    },
    onHide: () => void write(true),
    hiding: writing,
  };

  // The steps don't hang on the card, so they stay open after it goes.
  const flow =
    stepsOpen && join && joinFlow
      ? {
          ...join,
          ...joinFlow,
          namespace: namespaceName,
          phone,
          offline: false,
          released: navigation.released,
          navigation,
          onClose: () => {
            setStepsOpen(false);
            refresh();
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
            lifecycle={{
              ...lifecycle,
              onOpenChangeComplete: (opened) => {
                lifecycle.onOpenChangeComplete(opened);
                // The button that opened the steps goes with the card.
                if (!opened && document.activeElement === document.body)
                  document
                    .querySelector<HTMLElement>("[data-overview-root]")
                    ?.focus({ preventScroll: true });
              },
            }}
          />
        )}
      </OverlayPresence>
      <ToastRegion toaster={toaster} maxVisible={1} className={css.region} />
    </>
  );

  return { setup, aside };
}
