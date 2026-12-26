"use client";

import { useTranslations } from "#translator";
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

const levelKeys = [
  "ui.goalLive.chapterStrip.overview",
  "ui.goalLive.chapterStrip.chapters",
  "ui.goalLive.chapterStrip.detail",
] as const;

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
  const t = useTranslations();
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
          aria-label={t("ui.goalLive.chapterStrip.chaptersLabel")}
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
                at === seen
                  ? t("ui.goalLive.chapterStrip.chapterSeen", {
                      name: chapter.name,
                      dates: chapter.dates,
                    })
                  : t("ui.goalLive.chapterStrip.chapter", {
                      name: chapter.name,
                      dates: chapter.dates,
                    })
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
                      <span>{t("ui.goalLive.chapterStrip.youWereHere")}</span>
                    </>
                  )}
                </span>
              )}
            </button>
          ))}
        </nav>
        {scene.round && scene.chapters.length > 0 && (
          <span className={css.roundAge}>
            {t("ui.goalLive.chapterStrip.updated", { age: scene.round.age })}
          </span>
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
              {t("ui.goalLive.chapterStrip.now")}
            </Button>
          </div>
        )}
        <SegmentedControl
          size={task ? "page-action" : "touch"}
          orientation={enlargedText ? "vertical" : "horizontal"}
          aria-label={t("ui.goalLive.chapterStrip.zoom")}
          value={String(level)}
          onValueChange={(value) => {
            if (typeof value === "string") zoom(Number(value));
          }}
        >
          {levelKeys.map((key, i) => (
            <SegmentedControlItem key={key} value={String(i)}>
              {t(key)}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
      </div>
    </footer>
  );
});
