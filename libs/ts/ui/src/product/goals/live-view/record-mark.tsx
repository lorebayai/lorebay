"use client";

import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { HarnessLogo } from "../../../product/agents/harness-logo";
import { personInitials } from "../../../product/shared/person-initials";
import { Tile } from "../../../primitives/tile";
import type { CSSProperties } from "react";
import styles from "./record-mark.module.css";

const tileTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export type RoadActor = {
  name: string;
  bareName?: string;
  initials?: string;
  avatar?: string;
  harness?: string;
  tint?: 1 | 2 | 3;
};

export function RecordMark({
  actor,
  size = "sm",
}: {
  actor: RoadActor;
  size?: "xs" | "sm" | "md" | "lg";
}) {
  const initials = (
    actor.initials ?? personInitials(actor.bareName ?? actor.name, 1)
  ).toUpperCase();
  return actor.harness || actor.tint ? (
    <Tile
      className={styles.tile}
      size={size}
      letter={Array.from(initials)[0] ?? ""}
      tone={tileTones[actor.tint ?? 1]}
    />
  ) : (
    <Avatar size={size} aria-hidden="true">
      {actor.avatar && <AvatarImage src={actor.avatar} alt="" />}
      <AvatarFallback>{initials}</AvatarFallback>
    </Avatar>
  );
}

export function RecordHarness({ actor }: { actor: RoadActor }) {
  return actor.harness ? (
    <HarnessLogo
      className={styles.harness}
      harness={actor.harness}
      namedBy={actor.bareName ?? actor.name}
      presentation="nested"
    />
  ) : null;
}

export function CanvasActorTile({
  actor,
  size,
  announce,
}: {
  actor: RoadActor;
  size: number;
  announce?: boolean;
}) {
  return (
    <Tile
      className={styles.tile}
      style={{ "--actor-edge": `${String(size)}px` } as CSSProperties}
      letter={
        Array.from(actor.initials ?? actor.bareName ?? actor.name)[0] ?? ""
      }
      label={announce ? actor.name : undefined}
      tone={tileTones[actor.tint ?? 1]}
    />
  );
}
