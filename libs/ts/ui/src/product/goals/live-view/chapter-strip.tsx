"use client";

import { Button } from "../../../primitives/button";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { ArrowRight } from "lucide-react";
import { memo, useState, type CSSProperties, type ReactNode } from "react";
import { lastSeenChapter } from "./layout";
import type { GoalRoad } from "./records";
import css from "./road.module.css";

const levels = ["Overview", "Chapters", "Detail"] as const;

export const ChapterStrip = memo(function ChapterStrip({
  scene,
  level,
  openChapter,
  zoom,
  goHome,
  atNow,
  enlargedText,
  trackVisits,
  task,
}: {
  scene: GoalRoad & { round?: { age: string } };
  level: number;
  openChapter: (id: string) => void;
  zoom: (level: number) => void;
  goHome: () => void;
  atNow: boolean;
  enlargedText: boolean;
  trackVisits: boolean;
  task?: { active?: string; arrivals?: ReactNode };
}) {
  const [hover, setHover] = useState<string>();
  const [focus, setFocus] = useState<string>();
  const seen = trackVisits ? lastSeenChapter(scene) : -1;
  const dense = task ? scene.chapters.length > 10 : scene.chapters.length >= 30;
  return (
    <footer
      className={css.strip}
      data-enlarged-text={enlargedText || undefined}
      data-task-strip={task ? "" : undefined}
    >
      <div className={css.stripLeft}>
        <nav
          className={css.stripMarks}
          data-ticks={dense || undefined}
          aria-label="Chapters"
          style={
            {
              "--seen-share":
                String(
                  trackVisits
                    ? ((seen + 1) / Math.max(1, scene.chapters.length)) * 100
                    : 100,
                ) + "%",
            } as CSSProperties
          }
        >
          {scene.chapters.map((chapter, at) => (
            <button
              type="button"
              key={chapter.id}
              aria-label={
                chapter.name +
                ", " +
                chapter.dates +
                (at === seen ? " · You were here" : "")
              }
              aria-current={
                (task ? task.active === chapter.id : chapter.live)
                  ? "step"
                  : undefined
              }
              data-new={(trackVisits && at > seen) || undefined}
              onPointerEnter={(event) => {
                if (event.pointerType !== "touch") setHover(chapter.id);
              }}
              onPointerLeave={() => {
                setHover(undefined);
              }}
              onFocus={() => {
                setFocus(chapter.id);
              }}
              onBlur={() => {
                setFocus(undefined);
              }}
              onClick={() => {
                openChapter(chapter.id);
              }}
            >
              {(hover === chapter.id || focus === chapter.id) && (
                <span aria-hidden="true" className={css.stripLabel}>
                  <strong>{chapter.name}</strong> <span>{chapter.dates}</span>
                  {at === seen && (
                    <>
                      {" "}
                      <span>You were here</span>
                    </>
                  )}
                </span>
              )}
            </button>
          ))}
        </nav>
        {scene.round && scene.chapters.length > 0 && (
          <span className={css.roundAge}>Updated {scene.round.age}</span>
        )}
      </div>
      <div className={css.stripTools}>
        {task?.arrivals}
        {!atNow && (
          <div className={css.stripReturn}>
            <Button
              size={task ? "page-action" : "touch"}
              density="compact"
              variant="ghost"
              trailingIcon={ArrowRight}
              onClick={goHome}
            >
              Now
            </Button>
          </div>
        )}
        <SegmentedControl
          size={task ? "page-action" : "touch"}
          orientation={enlargedText ? "vertical" : "horizontal"}
          aria-label="Canvas zoom"
          value={String(level)}
          onValueChange={(value) => {
            if (typeof value === "string") zoom(Number(value));
          }}
        >
          {levels.map((label, i) => (
            <SegmentedControlItem key={label} value={String(i)}>
              {label}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
      </div>
    </footer>
  );
});
