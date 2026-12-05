"use client";

import type { Ask } from "./records";
import type { LiveView, Open } from "./view-model";
function requestWords(ask: Ask) {
  return ask.barTitle ?? ask.short;
}

import { WaitingRequestBar } from "@lorebay/ui/goal-live-road";
import { useActorDirectory } from "./actors";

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
        held ? held.answer.answer + " · Answer pending" : requestWords(ask)
      }
      amount={ask.request.amount ? ask.figure?.value : undefined}
      action={ask.act}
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
