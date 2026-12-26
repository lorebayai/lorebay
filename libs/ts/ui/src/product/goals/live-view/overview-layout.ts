import type { Translate } from "../../../../messages";
import type { Chapter, Step } from "./records";
import { tallies } from "./records";

type CaptionWidths = (words: string, lines: number) => number;

type Stop = {
  kind: "start" | "earlier" | "chapter" | "now" | "step" | "more";
  title: string;
  tally?: string;
  chapter?: Chapter;
  step?: Step;
};

export function chapterTally(t: Translate, chapter: Chapter) {
  const dead = chapter.things.filter(
    (thing) => thing.kind === "dead-end",
  ).length;
  const counts = tallies(t, chapter, 4);
  const result = counts.find(({ kind }) => kind === "made");
  const lines = [
    result?.text,
    dead ? t("ui.goalLive.liveRoad.deadEnds", { count: dead }) : undefined,
    ...counts.filter((item) => item !== result).map(({ text }) => text),
  ].filter(Boolean);
  return (
    lines.slice(0, 2).join(" · ") ||
    t("ui.goalLive.liveRoad.notes", { count: chapter.notes })
  );
}

export function overviewLayout(
  t: Translate,
  past: readonly Chapter[],
  live: Chapter | undefined,
  steps: readonly Step[],
  width: number,
  height: number,
  stageHeight: number,
  scale: number,
  startLabel: string,
  widths: CaptionWidths,
) {
  return layoutOverview(
    t,
    past,
    live,
    steps,
    width,
    height,
    stageHeight,
    scale,
    startLabel,
    widths,
    false,
  );
}

export function periodOverviewLayout(
  ...args: Parameters<typeof overviewLayout>
) {
  return layoutOverview(...args, true);
}

export function overviewPeriodLines(t: Translate, chapter: Chapter) {
  return {
    dates: chapter.dates,
    tally: t("ui.goalLive.liveRoad.tasksEnded", { count: chapter.tasksDone }),
    spend: chapter.spend ?? t("ui.goalLive.liveRoad.spendNotReported"),
  };
}

function layoutOverview(
  t: Translate,
  past: readonly Chapter[],
  live: Chapter | undefined,
  steps: readonly Step[],
  width: number,
  height: number,
  stageHeight: number,
  scale: number,
  startLabel: string,
  widths: CaptionWidths,
  period: boolean,
) {
  const amplitude =
    scale > 1
      ? stageHeight / 6
      : Math.min(62, Math.max(16, (height - 210) / 3));
  const chapters: Stop[] = past.map((chapter) => ({
    kind: "chapter",
    chapter,
    title: chapter.name,
    tally: period ? undefined : chapterTally(t, chapter),
  }));
  const planned: Stop[] = steps.map((step) => ({
    kind: "step",
    step,
    title: step.title,
  }));
  function arrange(visible: number, next: number) {
    const hidden = past.length - visible;
    const stops: Stop[] = [{ kind: "start", title: startLabel }];
    if (hidden)
      stops.push({
        kind: "earlier",
        title: t("ui.goalLive.overviewRoad.earlierCount", { count: hidden }),
      });
    stops.push(...chapters.slice(hidden));
    if (live) stops.push({ kind: "now", title: live.name, chapter: live });
    stops.push(...planned.slice(0, next));
    if (next < planned.length)
      stops.push({
        kind: "more",
        title: next
          ? t("ui.goalLive.overviewRoad.moreCount", {
              count: planned.length - next,
            })
          : t("ui.goalLive.overviewRoad.stepsCount", { count: planned.length }),
      });
    const boxes: {
      stop: Stop;
      w: number;
      x: number;
      y: number;
      above: boolean;
    }[] = [];
    let end = 0;
    for (const [i, stop] of stops.entries()) {
      const w = Math.max(
        34 * scale,
        Math.ceil(
          widths(
            stop.title,
            ["earlier", "more", "start"].includes(stop.kind) ? 1 : 3,
          ) * 1.09,
        ) + 3,
        stop.tally ? widths(stop.tally, 1) : 0,
        ...(period && stop.chapter
          ? Object.values(overviewPeriodLines(t, stop.chapter)).map((words) =>
              widths(words, width >= 520 ? 1 : 3),
            )
          : []),
      );
      const prev = boxes[i - 1],
        sameSide = boxes[i - 2];
      const x = Math.max(
        6 + w / 2,
        prev ? prev.x + 49 * scale : 0,
        sameSide ? sameSide.x + (sameSide.w + w) / 2 + 15 : 0,
      );
      const above = i % 2 === 1;
      const y =
        height / 2 +
        (above ? -1 : 1) * amplitude * (0.6 + 0.4 * Math.sin(i * 0.8) ** 2);
      boxes.push({ stop, w, x, y, above });
      end = Math.max(end, x + w / 2 + 8);
    }
    const extra = width - end;
    if (extra >= 0) {
      boxes.forEach((box, i) => {
        box.x += (extra * (i + 0.5)) / boxes.length;
      });
      // Give short headlines their natural width where their neighbors leave room.
      boxes.forEach((box, i) => {
        const prev = boxes[i - 2],
          next = boxes[i + 2];
        const left = prev ? prev.x + prev.w / 2 + 15 : 6;
        const right = next ? next.x - next.w / 2 - 15 : width - 8;
        box.w = Math.max(
          box.w,
          Math.min(
            240 * scale,
            widths(box.stop.title, 1) + 4,
            2 * (box.x - left),
            2 * (right - box.x),
          ),
        );
      });
    }
    return { boxes, fits: extra >= 0 };
  }
  for (let visible = past.length; visible >= 0; visible--) {
    for (let next = steps.length; next >= 0; next--) {
      const result = arrange(visible, next);
      if (result.fits) return result.boxes;
    }
  }
  return arrange(0, 0).boxes;
}
