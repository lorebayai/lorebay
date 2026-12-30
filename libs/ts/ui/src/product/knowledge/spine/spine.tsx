"use client";

import { useTranslations } from "#translator";
import { useLayoutEffect, useRef } from "react";
import { useFormats } from "../../../format";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "../../../primitives/tooltip";
import { cx } from "../../../styles/cx";
import { coverColors, type CoverHue } from "../cover";
import styles from "./spine.module.css";

export interface PathPart {
  id: string;
  name: string;
  hue: CoverHue;
}

export interface SpineProps {
  folder: PathPart;
  depth: number;
  edge?: boolean;
  onOpen: (keyboard: boolean) => void;
}

export function Spine({ folder, depth, edge, onOpen }: SpineProps) {
  const t = useTranslations();
  const Trigger = edge ? TooltipTrigger : "button";
  const trigger = (
    <Trigger
      type="button"
      className={cx(styles.spine, coverColors(folder.hue))}
      data-trail-track={folder.id}
      data-spine=""
      data-depth={depth}
      data-edge={edge || undefined}
      aria-label={t("ui.knowledge.spine.backTo", { name: folder.name })}
      onClick={(event) => {
        onOpen(event.detail === 0);
      }}
    >
      {!edge && <span className={styles.spineLabel}>{folder.name}</span>}
    </Trigger>
  );
  return edge ? (
    <Tooltip>
      {trigger}
      <TooltipContent>{folder.name}</TooltipContent>
    </Tooltip>
  ) : (
    trigger
  );
}

export function PathBar({
  levels,
  count,
  onStep,
}: {
  levels: readonly PathPart[];
  /** Left out where the page states the folder's entries under the bar. */
  count?: number;
  onStep: (depth: number, keyboard: boolean) => void;
}) {
  const t = useTranslations();
  const formats = useFormats();
  const ref = useRef<HTMLElement>(null);
  const location = levels.map(({ id }) => id).join("/");
  useLayoutEffect(() => {
    const element = ref.current;
    if (!element) return;
    const pin = () => {
      const rtl = getComputedStyle(element).direction === "rtl";
      element.scrollLeft = element.scrollWidth * (rtl ? -1 : 1);
    };
    pin();
    const observer = new ResizeObserver(pin);
    observer.observe(element);
    for (const level of element.children) observer.observe(level);
    return () => {
      observer.disconnect();
    };
  }, [location]);
  return (
    <nav
      ref={ref}
      className={styles.levels}
      data-path-bar=""
      aria-label={t("ui.knowledge.spine.foldersAbove")}
    >
      {levels.map((folder, depth) => {
        const className = cx(styles.level, coverColors(folder.hue));
        return depth === levels.length - 1 ? (
          <span key={folder.id} className={className} aria-current="page">
            <span className={styles.label} dir="auto">
              {folder.name}
            </span>
            {count !== undefined && <small>{formats.number(count)}</small>}
          </span>
        ) : (
          <button
            key={folder.id}
            type="button"
            className={className}
            data-depth={depth}
            title={folder.name}
            onClick={(event) => {
              onStep(depth, event.detail === 0);
            }}
          >
            <span className={styles.label} dir="auto">
              {folder.name}
            </span>
          </button>
        );
      })}
    </nav>
  );
}
