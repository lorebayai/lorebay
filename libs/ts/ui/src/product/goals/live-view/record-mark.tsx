"use client";

import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Tile } from "../../../primitives/tile";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../../primitives/tooltip";
import { VendorMark } from "../../../brand/vendor-mark";
import {
  HarnessLogo,
  resolveHarness,
} from "../../../product/agents/harness-logo";
import { personInitials } from "../../../product/shared/person-initials";
import { cx } from "../../../styles/cx";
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
  badge = false,
}: {
  actor: RoadActor;
  size?: "xs" | "sm" | "md" | "lg";
  badge?: boolean;
}) {
  const bare = actor.bareName ?? actor.name;
  const initials = (actor.initials ?? personInitials(bare, 1)).toUpperCase();
  const isAgent = Boolean(actor.harness || actor.tint);
  const mark = isAgent ? (
    <Tile
      className={styles.tile}
      size={size}
      letter={Array.from(initials)[0] ?? ""}
      tone={tileTones[actor.tint ?? 1]}
      aria-hidden={badge ? true : undefined}
    />
  ) : (
    <Avatar size={size} aria-hidden="true">
      {actor.avatar && <AvatarImage src={actor.avatar} alt="" />}
      <AvatarFallback>{initials}</AvatarFallback>
    </Avatar>
  );
  if (!badge || !actor.harness) return mark;
  const tool = resolveHarness(actor.harness);
  const label = `${bare}, ${tool.name}`;
  const large = size === "md" || size === "lg";
  return (
    <Tooltip type="label">
      <TooltipTrigger
        render={
          <span
            className={cx(styles.badged, large && styles.badgedLarge)}
            role="img"
            aria-label={label}
          />
        }
      >
        {mark}
        <span className={styles.corner} aria-hidden="true">
          <VendorMark vendor={tool.name} kind="tool" className={styles.glyph} />
        </span>
      </TooltipTrigger>
      <TooltipContent align="center" sideOffset={8}>
        {label}
      </TooltipContent>
    </Tooltip>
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
