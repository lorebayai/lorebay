import type { Plane, Point } from "../../../patterns/canvas";
import { roadOffset, roadPath } from "./layout";
import type { Chapter } from "./records";

const minimumTaskCaptionWidth = 40;

export function foldedTaskCaptionWidth(
  latest: number,
  nowWidth: number,
  x: number,
) {
  return Math.max(0, 2 * (latest - nowWidth / 2 - x - 10));
}

export function taskRoadLayout(
  chapters: readonly Chapter[],
  level: number,
  width: number,
  height: number,
  hasChildren: boolean,
  arrivals: boolean,
  earlierDetail: boolean,
  tourCount = 0,
) {
  const scale = width >= 1500 && height >= 610 ? 1.25 : 1;
  const compact = width < 780;
  const narrow = width < 520;
  const extent = narrow ? Math.max(650, width) : width;
  const short = height < 435;
  const length = chapters.length;
  const folded = level < 2 && length >= (level === 0 ? 10 : 30);
  const stepping = level === 1 && arrivals;
  const tight = compact && (folded || stepping);
  const nowWidth = Math.min(
    (tight ? 290 : compact ? 314 : 380) * scale,
    narrow ? width - 32 : width * (tight ? 0.43 : 0.54),
  );
  const shelfWidth = Math.min(
    (tight ? 180 : compact ? 214 : 260) * scale,
    narrow ? width - 32 : width * (tight ? 0.28 : 0.4),
  );
  const shelfGap = (tight ? 26 : compact ? 32 : 62) * scale;
  const foldedNowX = extent - shelfWidth - shelfGap - nowWidth / 2 - 24;
  const groupX = compact ? 63 : 81 * scale;
  const foldedRoom = Math.max(74, foldedNowX - nowWidth / 2 - groupX);
  const lastFoldedX = groupX + foldedRoom * 0.75;
  const touring =
    folded &&
    level === 1 &&
    (tourCount > 3 ||
      (tourCount > 1 &&
        foldedTaskCaptionWidth(foldedNowX, nowWidth, lastFoldedX) <
          minimumTaskCaptionWidth));
  const shownCount = touring ? Math.max(3, tourCount) : 3;
  const foldedLayout = folded && !touring;
  const foldedChapters = foldedLayout && level === 1;
  const margin = level === 0 ? Math.min(132, width * 0.16) : 30;
  const room = Math.max(120, extent - 2 * margin - Math.min(shelfWidth, 160));
  const pitch =
    level === 0
      ? Math.max(14, room / length)
      : length >= 10 && level === 1 && !touring
        ? 94
        : (compact ? 151 : 213) * scale;
  const recentGap =
    level === 0
      ? Math.max(pitch, 34)
      : nowWidth / 2 + (compact ? 97 : 141) * scale;
  const lead = Math.max(margin + 64, (extent - nowWidth - shelfWidth) * 0.46);
  const roadY = Math.round(
    height *
      (level === 2
        ? short
          ? 0.71
          : 0.67
        : hasChildren && level === 1
          ? 0.34
          : short
            ? 0.48
            : 0.51),
  );
  const variance = Math.min(height, scale > 1 ? 800 : 540);
  const trackY =
    level === 2 && earlierDetail
      ? roadY + Math.min(46, (height - roadY) / 3)
      : roadY;
  const y = (index: number) =>
    trackY +
    roadOffset(index, level, variance) *
      (level === 0 && scale > 1 ? 1.3 : 0.84);
  const foldedStart = { x: 18, y: roadY - 15 };
  const controlY = roadY + 38 * scale;
  const onCurve = (x: number): Point => {
    const time = (x - foldedStart.x) / Math.max(1, foldedNowX - foldedStart.x);
    return {
      x,
      y:
        (1 - time) ** 2 * foldedStart.y +
        2 * (1 - time) * time * controlY +
        time ** 2 * roadY,
    };
  };

  const points = chapters.map((chapter, index) => {
    const current = index === length - 1;
    let point: Point;
    if (foldedChapters) {
      point = onCurve(
        current
          ? foldedNowX
          : index === length - 2
            ? lastFoldedX
            : groupX + foldedRoom * (index === length - 3 ? 0.44 : 0),
      );
    } else if (foldedLayout) {
      point = {
        x: margin + room * (0.46 + Math.max(0, index - length + 3) * 0.255),
        y: y(index),
      };
    } else if (stepping && !touring && index >= length - 3 && !current) {
      const newestLeft = lead + (length - 2) * pitch + recentGap - nowWidth / 2;
      const distance = compact
        ? 37 + (length - 2 - index) * 51
        : 68 + (length - 2 - index) * 112;
      point = { x: newestLeft - distance * scale, y: y(index) };
    } else {
      point = {
        x:
          level === 0
            ? margin + index * pitch
            : lead +
              index * pitch +
              (current
                ? length === 1
                  ? nowWidth * 0.43
                  : recentGap - pitch
                : 0),
        y: y(index),
      };
    }
    return { ...point, chapter, index };
  });
  const latest = points.at(-1) ?? { x: lead + nowWidth / 2, y: roadY };
  const start = foldedChapters
    ? foldedStart
    : {
        x: Math.max(
          18,
          (points[0]?.x ?? latest.x) -
            (level === 0 ? 68 : length === 1 ? nowWidth / 2 + 70 : 110),
        ),
        y: y(-1) - 5,
      };
  const firstShown = points.at(-shownCount);
  const group =
    folded && length > shownCount
      ? touring && firstShown
        ? { x: firstShown.x - pitch, y: y(firstShown.index - 1) }
        : level === 1
          ? onCurve(groupX)
          : { x: Math.max(75, margin), y: roadY - 14 }
      : undefined;
  const finish = {
    x:
      latest.x +
      (level === 0
        ? shelfWidth * 0.67 + 34
        : nowWidth / 2 + shelfWidth / 2 + shelfGap),
    y: foldedChapters ? roadY - 22 * scale : y(length),
  };
  const shown = group ? points.slice(-shownCount) : points;
  const path = foldedChapters
    ? `M${String(start.x)},${String(start.y)} Q${String((start.x + latest.x) / 2)},${String(controlY)} ${String(latest.x)},${String(latest.y)}`
    : roadPath([start, ...(group ? [group] : []), ...shown]);
  const plane: Plane = {
    box: {
      x: 0,
      y: 0,
      w: Math.max(extent, finish.x + shelfWidth / 2 + 24),
      h: height,
    },
    spans: [
      ...points.map(({ x, chapter, index }) => {
        const span = index === length - 1 ? nowWidth : Math.min(156, pitch);
        return { id: chapter.id, x: x - span / 2, w: span };
      }),
      { id: "finish", x: finish.x - shelfWidth / 2, w: shelfWidth + 24 },
    ],
    fit: level === 0 ? "all" : "height",
    min: level === 0 ? 0.56 : 0.92,
    max: 1,
  };
  return {
    plane,
    foldedChapters,
    start,
    latest,
    finish,
    group,
    shown,
    path,
    points,
    nowWidth,
    shelfWidth,
    roadY,
    scale,
    compact,
    narrow,
    short,
    detailWidth: Math.max(250, Math.min(width - shelfWidth - 48, 810 * scale)),
  };
}
