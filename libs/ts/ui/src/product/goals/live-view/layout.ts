import type { Plane, Point, Span } from "../../../patterns/canvas";
import { liveChapter, pastChapters, type GoalRoad } from "./records";

import type { overviewLayout } from "./overview-layout";

const roadHandle = 0.46;

export function lastSeenChapter(scene: GoalRoad) {
  return scene.chapters.findIndex(({ id }) => id === scene.lastSeenChapterId);
}

export function roadOffset(number: number, level: number, height: number) {
  const amplitude = Math.min(level === 1 ? 48 : 72, height * 0.09);
  return Math.sin(number * 1.71 - 0.77) * amplitude;
}

export function roadPath(points: readonly Point[]) {
  return points
    .map(({ x, y }, index) => {
      const previous = points[index - 1];
      if (!previous) return `M${String(x)},${String(y)}`;
      const handle = (x - previous.x) * roadHandle;
      return `C${String(previous.x + handle)},${String(previous.y)} ${String(x - handle)},${String(y)} ${String(x)},${String(y)}`;
    })
    .join(" ");
}

export function roadPointBetween(first: Point, last: Point, progress: number) {
  const t = progress;
  const inverse = 1 - t;
  const dx = last.x - first.x;
  const dy = last.y - first.y;
  const x =
    first.x +
    dx *
      (3 * inverse ** 2 * t * roadHandle +
        3 * inverse * t ** 2 * (1 - roadHandle) +
        t ** 3);
  const y = first.y + dy * (3 * inverse * t ** 2 + t ** 3);
  const run =
    3 *
    dx *
    (roadHandle * (inverse ** 2 + t ** 2) +
      2 * (1 - 2 * roadHandle) * inverse * t);
  const rise = 6 * dy * inverse * t;
  return { x, y, angle: (Math.atan2(rise, run) * 180) / Math.PI };
}

export function detailClearance(
  height: number,
  start: number,
  width: number,
  road: readonly Point[],
  stations: readonly (Point & { radius: number })[],
) {
  const end = start + width;
  let top = height / 2;
  let bottom = height / 2;
  for (let index = 1; index < road.length; index++) {
    const previous = road[index - 1];
    const current = road[index];
    if (!previous || !current) continue;
    if (current.x < start || previous.x > end) continue;
    top = Math.min(top, previous.y - 4, current.y - 4);
    bottom = Math.max(bottom, previous.y + 4, current.y + 4);
  }
  for (const { x, y, radius } of stations) {
    if (x + radius < start || x - radius > end) continue;
    top = Math.min(top, y - radius);
    bottom = Math.max(bottom, y + radius);
  }
  const above = Math.max(0, top - 24);
  const below = Math.max(0, height - bottom - 24);
  const useAbove = above >= below;
  return {
    above: useAbove,
    edge: useAbove ? height - above : height - below,
    room: Math.min(560, Math.max(above, below) - 8),
  };
}

export function layoutGoalRoad(
  scene: GoalRoad,
  width: number,
  height: number,
  rtl: boolean,
  enlarged: boolean,
  initialChapter?: string,
  chapterPitch = 162,
) {
  const compact = width < 860;
  const narrowRoad = width < 520 && scene.chapters.length > 0;
  const finish =
    width < 520 && enlarged
      ? Math.min(160, width / 2)
      : compact
        ? width >= 520
          ? 96
          : 66
        : enlarged
          ? 182.5
          : 146;
  const viewport = Math.max(1, width - finish);
  const now = narrowRoad
    ? Math.max(188, Math.min(280, viewport - 16))
    : width < 610
      ? Math.max(178, Math.min(280, viewport * 0.63))
      : compact
        ? Math.min(380, Math.max(272, width * 0.48))
        : Math.min(420, Math.max(380, width * 0.35)) * (enlarged ? 1.25 : 1);
  const ahead =
    width < 610
      ? Math.max(46, viewport * 0.19)
      : compact
        ? Math.min(210, Math.max(118, width * 0.23))
        : Math.min(430, Math.max(202, width * 0.24));
  const previous = Math.max(narrowRoad ? 128 : 20, viewport - now - ahead);
  const usable = narrowRoad ? previous + now + ahead : viewport;
  const past = pastChapters(scene);
  const shown = Math.min(
    past.length,
    width >= 1760 ? 4 : width >= 1260 ? 2 : 1,
  );
  const hidden = past.length - shown;
  const pastWidth = previous / Math.max(1, shown);
  const padding = shown || narrowRoad ? 0 : Math.max(previous - 50, 0);
  const nowSpan = {
    id: scene.chapters.at(-1)?.id ?? "now",
    x: previous - padding,
    w: now,
  };
  const nextSpan = {
    id: "next",
    x: previous + now - padding,
    w: ahead + padding,
  };
  const spans: Span[] = [
    ...past.map(({ id }, index) =>
      index < hidden
        ? { id, x: (index - hidden) * chapterPitch, w: chapterPitch }
        : { id, x: (index - hidden) * pastWidth, w: pastWidth },
    ),
    ...(scene.chapters.at(-1)?.live || !past.length ? [nowSpan] : []),
    nextSpan,
  ];

  const wrapStart = -hidden * chapterPitch;
  const planes = [0, 1, 2].map(
    () =>
      ({
        box: {
          x: rtl ? 0 : wrapStart,
          y: (height - Math.max(height, 270)) / 2,
          w: usable - wrapStart,
          h: Math.max(height, 270),
        },
        spans: rtl
          ? spans
              .map((span) => ({ ...span, x: usable - span.x - span.w }))
              .reverse()
          : spans,
        fit: "height",
        min: 1,
        max: 1,
      }) satisfies Plane,
  );
  const nowMiddle = nowSpan.x + nowSpan.w / 2;
  return {
    compact,
    finish,
    now,
    ahead,
    previous,
    usable,
    viewport,
    shown,
    hidden,
    pastWidth,
    wrapStart,
    spans,
    nowMiddle,
    planes,
    nextCount:
      width >= 1680
        ? 6
        : width >= 1260
          ? 3
          : compact
            ? width < 740
              ? 0
              : 1
            : 2,
    home: {
      span: scene.chapters.at(-1)?.live
        ? nowSpan.id
        : narrowRoad
          ? (past.at(-1)?.id ?? nextSpan.id)
          : nextSpan.id,
      at: narrowRoad ? 0.5 : (rtl ? usable - nowMiddle : nowMiddle) / usable,
      open: initialChapter,
    },
  };
}

export function placeGoalRoad({
  scene,
  geometry,
  overview,
  height,
  level,
  enlarged,
  smallPier,
  numberOfNext,
  remainingNext,
  focus,
}: {
  scene: GoalRoad & { keptVersion?: boolean; ended?: string };
  geometry: ReturnType<typeof layoutGoalRoad>;
  overview: ReturnType<typeof overviewLayout>;
  height: number;
  level: number;
  enlarged: boolean;
  smallPier: boolean;
  numberOfNext: number;
  remainingNext: number;
  focus?: string;
}) {
  const {
    spans,
    wrapStart,
    previous,
    now,
    nowMiddle,
    usable: roadWidth,
    compact,
    finish,
    ahead,
  } = geometry;
  const usable = level === 0 ? geometry.viewport : roadWidth;
  const past = pastChapters(scene);
  const live = liveChapter(scene);
  const initialEmpty = !scene.chapters.length;
  const starting = !!live && past.length === 0;
  const kept = scene.keptVersion;
  const dropped = scene.endState === "dropped";
  const baseline = height / 2;
  const offset = (index: number) => roadOffset(index + 1, level, height);
  const pastPoints = past.map((chapter, index) => {
    const span = spans[index] ?? { x: 0, w: 0 };
    return {
      x: span.x + span.w / 2,
      y: baseline + offset(index),
      closure: chapter.ended,
    };
  });
  const opening = { x: wrapStart - 4, y: baseline };
  const nowPoint = {
    x: starting ? previous + now / 2 : nowMiddle,
    y: baseline + offset(past.length),
  };
  const startPoint = { x: Math.max(33, previous - 52), y: baseline };
  const edge = { x: usable, y: baseline };
  const finishContent = smallPier
    ? 72
    : compact
      ? Math.max(56, finish - 40)
      : enlarged
        ? 140
        : 112;
  const finishInset = Math.max(0, 24 - (finish - finishContent) / 2);
  const finishPoint = { x: usable + finish / 2 - finishInset, y: baseline };
  const lastPastPoint = pastPoints.at(-1);
  const dropEnd =
    dropped && lastPastPoint
      ? { x: lastPastPoint.x + 49, y: lastPastPoint.y }
      : undefined;
  const completed =
    !dropped && !kept && !live && !initialEmpty && !!scene.ended;
  const travelled = [
    opening,
    ...pastPoints,
    ...(dropEnd ? [dropEnd] : completed ? [edge] : [nowPoint]),
  ];
  const aheadStart = starting
    ? startPoint
    : kept && lastPastPoint
      ? lastPastPoint
      : live || !pastPoints.length
        ? nowPoint
        : (lastPastPoint ?? nowPoint);
  const slots = numberOfNext + Number(remainingNext > 0);
  const nextPoints = Array.from({ length: slots }, (_, index) => {
    const x = usable - ahead + ((index + 0.5) * ahead) / slots;
    const progress = (x - aheadStart.x) / Math.max(1, usable - aheadStart.x);
    return { x, y: baseline + (aheadStart.y - baseline) * (1 - progress) ** 2 };
  });
  const upcoming = [
    initialEmpty ? opening : aheadStart,
    ...(starting || (kept && live && aheadStart !== nowPoint)
      ? [nowPoint]
      : []),
    ...nextPoints,
    edge,
    finishPoint,
  ];
  const travelledPoints =
    (live && !kept && !starting) || completed || dropEnd
      ? travelled
      : [opening, ...pastPoints];
  const lastTravelled = overview.reduce(
    (last, { stop }, i) =>
      stop.kind === "chapter" ||
      stop.kind === "earlier" ||
      (stop.kind === "now" && !starting && !kept)
        ? i
        : last,
    0,
  );
  const overviewEnd = overview[lastTravelled];
  const stopPoint =
    overviewEnd && dropped
      ? { x: Math.min(usable - 4, overviewEnd.x + 32), y: overviewEnd.y }
      : undefined;
  const overviewDone = [
    ...overview.slice(0, lastTravelled + 1),
    ...(completed ? [edge] : stopPoint ? [stopPoint] : []),
  ];
  const overviewAhead = [...overview.slice(lastTravelled), edge];
  const seen = lastSeenChapter(scene);
  const overviewLastRead = Math.max(
    0,
    overview.findLastIndex(
      ({ stop }) =>
        stop.kind === "earlier" ||
        (stop.kind === "chapter" && stop.chapter?.id === past[seen]?.id),
    ),
  );
  const overviewStartX = overview[overviewLastRead]?.x ?? 0;
  const overviewDistance = Math.max(
    1,
    (overviewDone.at(-1)?.x ?? overviewStartX) - overviewStartX,
  );
  const split = Math.min(seen + 1, Math.max(0, travelledPoints.length - 2));
  const visited = travelledPoints.slice(0, split + 1);
  const unseen = travelledPoints.slice(split);
  const startX = unseen[0]?.x ?? opening.x;
  const endX = unseen.at(-1)?.x ?? opening.x;
  const distance = Math.max(1, endX - startX);
  const arrivalAt = (index: number) =>
    index <= seen
      ? undefined
      : Math.max(
          0,
          Math.min(
            300,
            300 * (((pastPoints[index]?.x ?? startX) - startX) / distance),
          ),
        );
  const chapter =
    scene.chapters.find(({ id }) => id === focus) ?? live ?? past.at(-1);
  const point = chapter?.live
    ? nowPoint
    : pastPoints[past.findIndex(({ id }) => id === chapter?.id)];
  const sheetWidth = Math.max(
    0,
    Math.min(840, geometry.viewport - 24, Math.max(720, usable * 0.8)),
  );
  const sheetX = Math.max(
    chapter?.live && !focus ? 12 : wrapStart + 24,
    Math.min(
      usable - sheetWidth - 12,
      (point?.x ?? nowMiddle) - sheetWidth / 2,
    ),
  );
  const placement = detailClearance(
    height,
    sheetX,
    sheetWidth,
    dropped || completed
      ? travelledPoints
      : [...travelledPoints.filter(({ x }) => x <= aheadStart.x), ...upcoming],
    [
      ...pastPoints.map((point) => ({ ...point, radius: enlarged ? 34 : 27 })),
      ...(live ? [{ ...nowPoint, radius: enlarged ? 34 : 27 }] : []),
      ...nextPoints.map((point) => ({ ...point, radius: enlarged ? 30 : 24 })),
    ],
  );
  const sheetAbove = placement.above;
  const sheetEdge = placement.edge;
  const sheetRoom = placement.room;
  return {
    initialEmpty,
    starting,
    dropped,
    baseline,
    offset,
    pastPoints,
    nowPoint,
    startPoint,
    edge,
    finishContent,
    finishInset,
    finishPoint,
    dropEnd,
    completed,
    slots,
    nextPoints,
    upcoming,
    lastTravelled,
    stopPoint,
    overviewDone,
    overviewAhead,
    overviewLastRead,
    overviewStartX,
    overviewDistance,
    visited,
    unseen,
    startX,
    distance,
    arrivalAt,
    chapter,
    sheetWidth,
    sheetX,
    sheetAbove,
    sheetEdge,
    sheetRoom,
  };
}
