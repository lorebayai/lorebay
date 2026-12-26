"use client";

import { isolateText } from "../task-live-view/model";
import { outlineWords } from "../outline-words";
import type { Translate } from "@lorebay/ui/messages";
import { useTranslations } from "#translator";
import type { Ask } from "./records";
import type { LiveView, Open } from "./view-model";
import { WaitingRequestBar } from "@lorebay/ui/goal-live-road";
import { useActorDirectory } from "./actors";

export function requestAction(t: Translate, action: Ask["act"]) {
  return action === "Review"
    ? outlineWords.review(t)
    : t("web.goalOutlines.request.answer");
}

export function RequestBar({
  view,
  open,
  neutral,
  exclude,
  layout,
}: {
  view: LiveView;
  open: (target: Open) => void;
  neutral?: boolean;
  exclude?: string;
  layout: "canvas" | "outline";
}) {
  const t = useTranslations();
  const actorByName = useActorDirectory();
  const excluded = exclude;
  const choices = view.scene.asks.filter(({ id }) => id !== excluded);
  const active =
    view.ask?.id === excluded
      ? [
          ...view.scene.asks.slice(view.askAt + 1),
          ...view.scene.asks.slice(0, view.askAt),
        ].find(({ id }) => id !== excluded)
      : view.ask;
  const at = Math.max(
    0,
    choices.findIndex(({ id }) => id === active?.id),
  );
  const ask = choices[at];
  const remaining = choices.length;
  if (!ask) return null;
  const held = view.heldFor(ask.id);
  return (
    <WaitingRequestBar
      actor={actorByName(ask.who)}
      title={
        held
          ? t("web.goalOutlines.request.answerPending", {
              answer: isolateText(held.answer.answer),
            })
          : (ask.barTitle ?? ask.short)
      }
      amount={ask.request.amount ? ask.figure?.value : undefined}
      action={requestAction(t, ask.act)}
      position={at + 1}
      total={remaining}
      phone={view.phone}
      layout={layout}
      enlargedText={view.largeText}
      neutral={neutral}
      onPrevious={() => {
        view.turnAsk(-1, excluded);
      }}
      onNext={() => {
        view.turnAsk(1, excluded);
      }}
      onOpen={() => {
        open({ kind: "request", id: ask.id });
      }}
    />
  );
}
