"use client";

import {
  CanvasActorTile,
  RecordHarness,
  RecordMark,
  type RoadActor,
} from "@lorebay/ui/goal-live-road";
import { createContext, useContext } from "react";

const Actors = createContext<Readonly<Record<string, RoadActor>>>({});
export const LiveViewActors = Actors.Provider;

export function useActorDirectory() {
  const directory = useContext(Actors);
  return (name: string) => directory[name] ?? { name };
}

export function useActor(name: string): RoadActor {
  return useActorDirectory()(name);
}

export function Mark({
  name,
  size,
}: {
  name: string;
  size?: "xs" | "sm" | "md" | "lg";
}) {
  return <RecordMark actor={useActor(name)} size={size} />;
}

export function AgentHarness({ name }: { name: string }) {
  return <RecordHarness actor={useActor(name)} />;
}

export function AgentTile({
  name,
  size = 34,
  label,
}: {
  name: string;
  size?: number;
  label?: string;
  showHarness?: boolean;
}) {
  return (
    <CanvasActorTile
      actor={useActor(name)}
      size={size}
      announce={Boolean(label)}
    />
  );
}
