"use client";

import { useTranslations } from "#translator";
import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { useCanvasCamera } from "../../../patterns/canvas";
import {
  LiveRoadCamera,
  usePlacedChapters,
  useRoadWindow,
  watchRoadCaptions,
  watchRoadSize,
} from "./live-road-camera";
import { ChapterStrip } from "./chapter-strip";
import { Finish } from "./road-parts";
import { OverviewRoad } from "./overview-road";
import { ChaptersRoad } from "./chapters-road";
import { DetailRoad } from "./detail-road";
import { layoutGoalRoad, placeGoalRoad, roadPath } from "./layout";
import {
  fontFamilyOf,
  captionWidth,
  useCaptionWidths,
  type Caption,
} from "./measure-captions";
import {
  chapterTally,
  overviewLayout,
  overviewPeriodLines,
  periodOverviewLayout,
} from "./overview-layout";
import {
  useStoryMotion,
  type RoadMotion,
  type StoryMotion,
} from "./road-motion";
import type { RoadActor } from "./record-mark";
import type { NowCanvasLayout } from "./now-chapter-card";
import {
  liveChapter,
  pastChapters,
  plannedSteps,
  type Chapter,
  type GoalRoad,
} from "./records";
import { useMedia } from "./use-media";
import css from "./road.module.css";

export type RoadDestination =
  { kind: "chapter" | "step"; id: string } | { kind: "checks" | "plan" };
export interface GoalRoadCanvasProps {
  scene: GoalRoad & {
    periodEnd?: string;
    ended?: string;
    reported?: string;
    due: string;
    keptVersion?: boolean;
    reopened?: boolean | { previousEnd: string };
    unassigned?: boolean;
    round?: { age: string };
    finishException?: string;
    finishDecision?: string;
  };
  actor: RoadActor;
  actors: Readonly<Record<string, RoadActor>>;
  level: number;
  shortcuts?: boolean;
  trackVisits?: boolean;
  chapterId?: string;
  onLevel: (level: number) => void;
  onChapter: (chapterId?: string) => void;
  open: (target: RoadDestination) => void;
  openEarlier: () => void;
  selection?: ReadonlySet<string>;
  paused: boolean;
  phone: boolean;
  overlay?: boolean;
  requestBar?: ReactNode;
  renderNow: (
    chapter: Chapter,
    rows: number,
    layout: NowCanvasLayout,
  ) => ReactNode;
  renderDetail: (
    chapter: Chapter,
    availableHeight: number,
    style: CSSProperties,
  ) => ReactNode;
  playback?: RoadMotion;
}

export function GoalRoadCanvas({
  openEarlier,
  scene: latestScene,
  actor,
  actors,
  level,
  shortcuts,
  trackVisits = true,
  chapterId,
  onLevel,
  onChapter,
  open,
  selection,
  paused,
  phone,
  overlay,
  requestBar,
  renderNow,
  renderDetail,
  playback,
}: GoalRoadCanvasProps) {
  const t = useTranslations();
  const ref = useRef<HTMLDivElement>(null);
  const route = useRef<HTMLDivElement>(null);
  const textProbe = useRef<HTMLSpanElement>(null);
  const roadMask = useId();
  const largePier = useMedia("(min-width: 1920px)");
  const desktopPanel = overlay && !phone;
  const { visible, measure: measureWindow } = useRoadWindow();
  const [size, setSize] = useState({
    width: 1066,
    height: 545,
    stageHeight: 653,
    rtl: false,
    text: 16,
    family: "sans-serif",
    measured: false,
  });
  const [preview, setPreview] = useState<StoryMotion>();
  const [following, follow] = useState(!chapterId);
  const [stationFocusLevel, setStationFocusLevel] = useState<number>();
  const holdGeometry = !following || stationFocusLevel === level;
  const { placed: placedChapters, keepPlaces } = usePlacedChapters(
    latestScene.chapters,
    level !== 0 && holdGeometry,
  );
  const scene = useMemo(
    () =>
      keepPlaces ? { ...latestScene, chapters: placedChapters } : latestScene,
    [keepPlaces, latestScene, placedChapters],
  );
  const presented = useMemo(() => {
    if (!keepPlaces) return undefined;
    const current = new Map(
      latestScene.chapters.map((chapter) => [chapter.id, chapter]),
    );
    return new Map(
      placedChapters.map((previous) => {
        const chapter = current.get(previous.id);
        return [
          previous.id,
          chapter ? { ...chapter, live: previous.live } : previous,
        ];
      }),
    );
  }, [keepPlaces, latestScene.chapters, placedChapters]);
  const compactDetail = phone && level === 2;
  useLayoutEffect(() => {
    const node = route.current;
    const host = ref.current;
    const probe = textProbe.current;
    if (!node || !host || !probe) return;
    let scheduled = 0;
    const read = () => {
      const top = host.getBoundingClientRect().top + (phone ? 0 : scrollY);
      const text = parseFloat(
        getComputedStyle(document.documentElement).fontSize,
      );
      const available =
        text > 24
          ? 835
          : Math.max(
              phone ? (compactDetail ? 650 : 490) : 376,
              Math.floor(innerHeight - top - 41),
            );
      const height = String(available) + "px";
      const stageHeight = host.clientHeight;
      if (host.style.getPropertyValue("--stage-height") !== height) {
        cancelAnimationFrame(scheduled);
        scheduled = requestAnimationFrame(() => {
          host.style.setProperty("--stage-height", height);
          scheduled = requestAnimationFrame(read);
        });
        return;
      }
      const next = {
        width: node.clientWidth,
        height: node.clientHeight,
        stageHeight,
        rtl: getComputedStyle(node).direction === "rtl",
        family: fontFamilyOf(node),
        text,
        measured: true,
      };
      setSize((current) =>
        Object.entries(next).every(
          ([key, value]) => current[key as keyof typeof current] === value,
        )
          ? current
          : next,
      );
    };
    const stop = watchRoadSize([host, node, probe], read);
    return () => {
      stop();
      cancelAnimationFrame(scheduled);
    };
  }, [phone, compactDetail]);
  const live = liveChapter(scene);
  const period = Boolean(scene.periodEnd);
  const [initialChapter] = useState(chapterId);
  const focus = chapterId;
  const setFocus = onChapter;
  const { width, height, stageHeight, rtl, text, family: fontFamily } = size;
  const enlarged = width > 1500 && stageHeight > 820;
  const overviewScale = enlarged ? 1.25 : 1;
  const smallPier = width < 860 && width >= 520;
  const past = useMemo(() => pastChapters(scene), [scene]);
  const ordered = useMemo(() => plannedSteps(scene), [scene]);
  const fontWords = useMemo(
    () =>
      [
        scene.startLabel,
        ...past.map(({ name }) => name),
        live?.name,
        ...ordered.map(({ title }) => title),
      ].join(" "),
    [scene.startLabel, past, live?.name, ordered],
  );
  const fontKey = `${fontFamily}\n${fontWords}`;
  const [loadedFont, setLoadedFont] = useState<string>();
  useEffect(() => {
    if (!size.measured) return;
    let mounted = true;
    const ready = () => {
      if (mounted) setLoadedFont(fontKey);
    };
    void document.fonts
      .load(`600 1em ${fontFamily}`, fontWords)
      .then(ready, ready);
    return () => {
      mounted = false;
    };
  }, [fontFamily, fontKey, fontWords, size.measured]);
  const fontsReady = loadedFont === fontKey;
  const font = (size: number) => `600 ${String(size * text)}px ${fontFamily}`;
  const overviewFont = font(0.8125 * overviewScale);
  const chapterFont = font(enlarged ? 1.015625 : 0.8125);
  const nextFont = font(enlarged ? 1.015625 : 0.875);
  const overviewCaptions = useMemo(() => {
    const titles = [
      scene.startLabel,
      ...past.map(({ name }) => name),
      ...(live ? [live.name] : []),
      ...ordered.map(({ title }) => title),
    ];
    const labels = [
      ...Array.from({ length: past.length }, (_, index) =>
        t("ui.goalLive.overviewRoad.earlierCount", { count: index + 1 }),
      ),
      ...Array.from({ length: ordered.length }, (_, index) =>
        t("ui.goalLive.overviewRoad.moreCount", { count: index + 1 }),
      ),
      t("ui.goalLive.overviewRoad.stepsCount", { count: ordered.length }),
      ...(period ? [] : past.map((chapter) => chapterTally(t, chapter))),
    ];
    if (period) {
      const periods = live ? [...past, live] : past;
      titles.push(
        ...periods.flatMap((chapter) =>
          Object.values(overviewPeriodLines(t, chapter)),
        ),
      );
    }
    return [
      ...[...new Set(titles)].flatMap((words): Caption[] => [
        { font: overviewFont, words, lines: 1 },
        { font: overviewFont, words, lines: 3 },
      ]),
      ...[...new Set(labels)].map((words): Caption => ({
        font: overviewFont,
        words,
        lines: 1,
      })),
    ];
  }, [past, ordered, live, overviewFont, period, scene.startLabel, t]);
  const roadCaptions = useMemo(
    () => [
      ...past.map(({ name }): Caption => ({
        font: chapterFont,
        words: name,
        lines: 3,
      })),
      ...ordered.slice(0, 6).map(({ title }): Caption => ({
        font: nextFont,
        words: title,
        lines: 3,
      })),
    ],
    [past, ordered, chapterFont, nextFont],
  );
  const captionReady = useCaptionWidths(
    level === 0 ? overviewCaptions : roadCaptions,
    fontsReady && size.measured,
  );
  useCaptionWidths(level === 0 ? roadCaptions : overviewCaptions, captionReady);

  const measuredPitch = useMemo(
    () =>
      level === 1 && captionReady
        ? Math.max(
            162,
            ...past.map(
              ({ name }) =>
                Math.ceil(
                  captionWidth({ font: chapterFont, words: name, lines: 3 }) *
                    1.09,
                ) + 18,
            ),
          )
        : undefined,
    [level, captionReady, past, chapterFont],
  );
  const pitchKey = `${String(width)}:${chapterFont}`;
  const [placedPitch, setPlacedPitch] = useState<{
    value: number;
    key: string;
  }>();
  const keepPitch = holdGeometry && placedPitch?.key === pitchKey;
  if (
    measuredPitch !== undefined &&
    !keepPitch &&
    (placedPitch?.value !== measuredPitch || placedPitch.key !== pitchKey)
  )
    setPlacedPitch({ value: measuredPitch, key: pitchKey });
  const chapterPitch =
    level === 1
      ? ((!keepPitch ? measuredPitch : undefined) ?? placedPitch?.value ?? 162)
      : 162;
  const narrowViewport = width < 520;
  const enlargedText = narrowViewport && text > 24;
  const enlargedLayout = enlarged || (enlargedText && Boolean(scene.ended));
  const geometry = useMemo(
    () =>
      layoutGoalRoad(
        scene,
        width,
        height,
        rtl,
        enlargedLayout,
        initialChapter,
        chapterPitch,
      ),
    [scene, width, height, rtl, enlargedLayout, initialChapter, chapterPitch],
  );
  const {
    compact,
    previous,
    now,
    ahead,
    finish,
    hidden,
    pastWidth,
    planes: chapterPlanes,
    home,
    wrapStart,
    usable: roadWidth,
    viewport,
  } = geometry;
  const usable = level === 0 ? viewport : roadWidth;
  const wideRoad = level > 0 && roadWidth > viewport;
  const placeOverview = period ? periodOverviewLayout : overviewLayout;
  const measuredOverview = useMemo(
    () =>
      level === 0 && captionReady
        ? placeOverview(
            t,
            past,
            live,
            ordered,
            usable,
            height,
            stageHeight,
            overviewScale,
            scene.startLabel,
            (words, lines) =>
              captionWidth({
                font: overviewFont,
                words,
                lines: lines === 1 ? 1 : 3,
              }),
          )
        : undefined,
    [
      scene.startLabel,
      past,
      live,
      ordered,
      usable,
      height,
      stageHeight,
      overviewScale,
      level,
      overviewFont,
      captionReady,
      placeOverview,
      t,
    ],
  );
  const overviewKey = `${String(usable)}:${String(height)}:${String(stageHeight)}:${overviewFont}`;
  const [placedOverview, setPlacedOverview] = useState<{
    stops: NonNullable<typeof measuredOverview>;
    key: string;
  }>();
  const keepOverview = holdGeometry && placedOverview?.key === overviewKey;
  if (
    measuredOverview &&
    !keepOverview &&
    (measuredOverview !== placedOverview?.stops ||
      placedOverview.key !== overviewKey)
  )
    setPlacedOverview({ stops: measuredOverview, key: overviewKey });
  const overview = useMemo(() => {
    if (level !== 0) return [];
    if (measuredOverview && !keepOverview) return measuredOverview;
    const chapters = new Map(scene.chapters.map((item) => [item.id, item]));
    const steps = new Map(ordered.map((item) => [item.id, item]));
    return (placedOverview?.stops ?? []).flatMap((box) => {
      const { stop } = box;
      if (stop.chapter) {
        const chapter = chapters.get(stop.chapter.id);
        if (!chapter) return [];
        return [
          {
            ...box,
            stop: {
              ...stop,
              chapter,
              title: chapter.name,
              tally:
                !period && stop.kind === "chapter"
                  ? chapterTally(t, chapter)
                  : undefined,
            },
          },
        ];
      }
      if (stop.step) {
        const step = steps.get(stop.step.id);
        return step
          ? [{ ...box, stop: { ...stop, step, title: step.title } }]
          : [];
      }
      return [box];
    });
  }, [
    level,
    measuredOverview,
    keepOverview,
    scene.chapters,
    ordered,
    placedOverview,
    period,
    t,
  ]);
  const planes = useMemo(
    () =>
      chapterPlanes.map((plane, index) =>
        index
          ? plane
          : {
              ...plane,
              box: { x: 0, y: 0, w: viewport, h: height },
              fit: "all" as const,
              spans: overview.length
                ? overview
                    .map(({ stop, x, w }) => ({
                      id:
                        stop.chapter?.id ??
                        (stop.kind === "step" || stop.kind === "more"
                          ? "next"
                          : stop.kind),
                      x: rtl ? viewport - x - w / 2 : x - w / 2,
                      w,
                    }))
                    .sort((a, b) => a.x - b.x)
                : plane.spans,
            },
      ),
    [chapterPlanes, overview, viewport, height, rtl],
  );
  const roadReady =
    size.measured &&
    (level === 2 ||
      captionReady ||
      (level === 0 ? Boolean(placedOverview) : Boolean(placedPitch)));
  useLayoutEffect(() => {
    if (!narrowViewport || !roadReady) return;
    const stage = ref.current?.querySelector<HTMLElement>(
      "[data-stage-camera]",
    );
    const world = stage?.querySelector("[data-camera-world]");
    if (!stage || !world) return;
    const observed = new Set<Element>();
    const observer = new IntersectionObserver(
      (entries) => {
        for (const { target, intersectionRect } of entries) {
          const clipped =
            intersectionRect.width === 0 || intersectionRect.height === 0;
          target.toggleAttribute("data-camera-clipped", clipped);
          if (clipped && target.contains(document.activeElement))
            stage.focus({ preventScroll: true });
        }
      },
      { root: stage, threshold: [0, 0.001] },
    );
    const update = () => {
      for (const target of observed) {
        if (world.contains(target)) continue;
        observer.unobserve(target);
        observed.delete(target);
      }
      for (const target of world.querySelectorAll("button, a[href], summary")) {
        if (observed.has(target)) continue;
        observed.add(target);
        observer.observe(target);
      }
    };
    update();
    const records = new MutationObserver(update);
    records.observe(world, { childList: true, subtree: true });
    return () => {
      records.disconnect();
      observer.disconnect();
      for (const target of observed)
        target.removeAttribute("data-camera-clipped");
    };
  }, [narrowViewport, roadReady]);
  useLayoutEffect(() => {
    if (!roadReady) return;
    const stage = ref.current;
    if (!stage) return;
    return watchRoadCaptions(stage, Boolean(desktopPanel));
  }, [
    desktopPanel,
    roadReady,
    level,
    overview,
    selection,
    visible,
    width,
    height,
  ]);
  const {
    camera: cameraRef,
    stage,
    world,
    atNow,
  } = useCanvasCamera({
    planes,
    home,
    level,
    shortcuts,
    onLevel,
    onAtNowChange: follow,
    onNow: () => {
      resumeFollowing();
      onChapter(liveChapter(latestScene)?.id);
    },
    insets: noInsets,
    live: live?.id ?? scene.chapters.at(-1)?.id ?? "next",
    onFrame: (current) => {
      const away =
        Math.abs(current.x) > 2 ||
        Math.abs(current.y) > 2 ||
        Math.abs(current.s - 1) > 0.02;
      const node = route.current;
      if (node && node.hasAttribute("data-away") !== away)
        node.toggleAttribute("data-away", away);
      if (level !== 0) measureWindow(current);
    },
  });
  const resumeFollowing = useCallback(() => {
    cameraRef.current?.stage.focus({ preventScroll: true });
    setStationFocusLevel(undefined);
    follow(true);
  }, [cameraRef]);
  const holdingPlaces = useRef(keepPlaces);
  useLayoutEffect(() => {
    const wasKeeping = holdingPlaces.current;
    holdingPlaces.current = keepPlaces;
    if (
      wasKeeping &&
      !keepPlaces &&
      following &&
      (level !== 2 || !focus || focus === live?.id)
    )
      cameraRef.current?.now();
  }, [cameraRef, keepPlaces, following, focus, level, live?.id]);
  const go = useCallback(
    (value: number) => cameraRef.current?.toLevel(value),
    [cameraRef],
  );
  useStoryMotion(ref, paused || !roadReady ? undefined : playback, setPreview);
  const earlier = past.slice(0, hidden);
  const shown = past.slice(hidden);
  const measuredNextCount = useMemo(() => {
    const limit = Math.min(
      ordered.length,
      text > 22 ? Math.min(geometry.nextCount, 1) : geometry.nextCount,
    );
    if (level !== 1 || !limit) return limit;
    if (!captionReady) return undefined;
    for (let n = limit; n > 0; n--) {
      const slot = Math.min(112, ahead / (n + Number(n < ordered.length))) - 8;
      if (
        ordered
          .slice(0, n)
          .every(
            ({ title }) =>
              captionWidth({ font: nextFont, words: title, lines: 3 }) <= slot,
          )
      )
        return n;
    }
    return 0;
  }, [ordered, geometry.nextCount, level, ahead, text, nextFont, captionReady]);
  const [placedNextCount, setPlacedNextCount] = useState(0);
  if (
    level === 1 &&
    measuredNextCount !== undefined &&
    measuredNextCount !== placedNextCount
  )
    setPlacedNextCount(measuredNextCount);
  const howMany = Math.min(
    ordered.length,
    measuredNextCount ?? placedNextCount,
  );
  const next = ordered.slice(0, howMany);
  const rest = ordered.length - next.length;
  const detail = level === 2;
  const rowsVisible =
    !detail && (stageHeight <= 560 || height < 375 || width < 520) ? 2 : 3;
  const placement = useMemo(
    () =>
      placeGoalRoad({
        scene,
        geometry,
        overview,
        height,
        level,
        enlarged: enlargedLayout,
        smallPier,
        numberOfNext: next.length,
        remainingNext: rest,
        focus,
      }),
    [
      scene,
      geometry,
      overview,
      height,
      level,
      enlargedLayout,
      smallPier,
      next.length,
      rest,
      focus,
    ],
  );
  const {
    initialEmpty,
    dropped,
    baseline,
    edge,
    finishContent,
    finishInset,
    finishPoint,
    completed,
    slots,
    upcoming,
    chapter,
    sheetAbove,
  } = placement;
  const openedChapter = useRef<string>(undefined);
  const revealPending = useRef<string>(undefined);
  useLayoutEffect(() => {
    if (!detail) {
      openedChapter.current = undefined;
      revealPending.current = undefined;
      return;
    }
    if (!chapter || !focus || !size.measured) return;
    const cam = cameraRef.current;
    if (!cam) return;
    if (openedChapter.current !== chapter.id) {
      if (!openedChapter.current && chapter.id === initialChapter)
        cam.goHome(true);
      else if (chapter.live) cam.now();
      else cam.toSpan(chapter.id);
      openedChapter.current = chapter.id;
      revealPending.current = chapter.id;
    }
    if (revealPending.current === chapter.id) {
      const { sheetX, sheetWidth } = placement;
      const left = rtl ? usable - sheetX - sheetWidth : sheetX;
      if (left + sheetWidth < visible.left || left > visible.right) return;
      revealPending.current = undefined;
      cam.revealHorizontal(left, sheetWidth, 10);
    }
  }, [
    cameraRef,
    chapter,
    detail,
    focus,
    initialChapter,
    size.measured,
    visible,
    placement,
    usable,
    rtl,
  ]);
  const openChapter = useCallback(
    (id: string) => {
      if (!scene.chapters.some((chapter) => chapter.id === id)) follow(true);
      if (detail) setFocus(id);
      else open({ kind: "chapter", id });
    },
    [scene.chapters, detail, setFocus, open],
  );
  const latestLive = liveChapter(latestScene)?.id;
  const goHome = useCallback(() => {
    resumeFollowing();
    if (detail) setFocus(latestLive);
    cameraRef.current?.now();
  }, [detail, setFocus, latestLive, cameraRef, resumeFollowing]);
  const links = selection;
  const dim = (ids: string[]) => !!links && !ids.some((id) => links.has(id));
  const stageStyle = {
    "--overview-scale": overviewScale,
    "--past-shown": shown.length,
    "--hidden-stations": hidden,
    "--prior": String(previous) + "px",
    "--now": String(now) + "px",
    "--next": String(ahead) + "px",
    "--finish": String(finish) + "px",
    "--history-start": String(wrapStart) + "px",
    "--history-length": String(-wrapStart) + "px",
    "--past-width": String(pastWidth) + "px",
    "--chapter-pitch": String(chapterPitch) + "px",
    "--next-slots": slots,
    "--road-width": wideRoad ? String(roadWidth) + "px" : undefined,
  } as CSSProperties;
  return (
    <section
      className={css.story}
      data-story-body=""
      data-live-stage=""
      data-level={level}
      data-phone={phone || undefined}
      data-narrow-viewport={narrowViewport || undefined}
      data-enlarged-text={enlargedText || undefined}
      data-browsing={!atNow || undefined}
      data-paused={paused || undefined}
      data-playback={preview}
      ref={ref}
    >
      <span ref={textProbe} className={css.textProbe} aria-hidden="true" />
      <div
        className={css.requestSlot}
        data-hud=""
        data-uncovered={desktopPanel || undefined}
      >
        <div className={css.requestViewport}>{requestBar}</div>
      </div>
      <div
        className={css.route}
        ref={route}
        data-narrow={compact || undefined}
        data-wide-road={wideRoad || undefined}
        data-detail={detail || undefined}
        data-measuring={(level !== 2 && !roadReady) || undefined}
        data-empty={initialEmpty || undefined}
        data-ended={completed || undefined}
        data-sheet-above={sheetAbove || undefined}
        style={stageStyle}
      >
        <LiveRoadCamera
          kind="goal"
          className={css.cameraStage}
          stageRef={stage}
          worldRef={world}
          camera={cameraRef}
          shortcuts={shortcuts}
          onStationFocus={(focused) => {
            setStationFocusLevel(focused ? level : undefined);
          }}
        >
          {roadReady &&
            (level === 0 ? (
              <OverviewRoad
                overview={overview}
                period={period}
                placement={placement}
                height={height}
                usable={usable}
                rtl={rtl}
                roadMask={roadMask}
                preview={preview}
                overviewScale={overviewScale}
                enlarged={enlarged}
                actor={actor}
                actors={actors}
                open={open}
                openEarlier={openEarlier}
                openChapter={openChapter}
                expand={() => {
                  go(1);
                }}
              />
            ) : (
              <ChaptersRoad
                scene={scene}
                placement={placement}
                height={height}
                usable={usable}
                rtl={rtl}
                roadMask={roadMask}
                preview={preview}
                level={level}
                earlier={earlier.map(
                  (chapter) => presented?.get(chapter.id) ?? chapter,
                )}
                shown={shown.map(
                  (chapter) => presented?.get(chapter.id) ?? chapter,
                )}
                hidden={hidden}
                pastWidth={pastWidth}
                pastLength={past.length}
                focus={focus}
                setFocus={setFocus}
                live={live ? (presented?.get(live.id) ?? live) : undefined}
                actor={actor}
                actors={actors}
                next={next}
                rest={rest}
                now={now}
                ahead={ahead}
                visible={visible}
                rowsVisible={rowsVisible}
                phone={phone}
                compactCaptions={compact && !detail && width >= 520}
                omitCaptions={
                  compact && !detail && width >= 520 && pastWidth < 85
                }
                nowLayout={{
                  short: rowsVisible < 3,
                  compact,
                  enlarged,
                  enlargedText,
                }}
                open={open}
                openChapter={openChapter}
                dim={dim}
                renderNow={renderNow}
              >
                {detail && (
                  <DetailRoad
                    placement={placement}
                    chapter={
                      chapter
                        ? (presented?.get(chapter.id) ?? chapter)
                        : undefined
                    }
                    visible={visible}
                    rtl={rtl}
                    usable={usable}
                    render={renderDetail}
                  />
                )}
              </ChaptersRoad>
            ))}
        </LiveRoadCamera>
        <div className={css.finishPin} data-hud="">
          {!dropped && (
            <svg
              className={css.pierRoad}
              width={finish}
              height={height}
              aria-hidden="true"
            >
              <path
                className={
                  completed || preview === "achieved"
                    ? css.routeDone
                    : css.routeAhead
                }
                d={roadPath(
                  completed || level === 0 ? [edge, finishPoint] : upcoming,
                )}
                transform={"translate(" + String(-usable) + ",0)"}
              />
              {scene.ended && (
                <path
                  className={css.closingBars}
                  d={`M${String(finish / 2 - finishInset - 12)},${String(baseline - 11)}v22m5,-22v22`}
                />
              )}
            </svg>
          )}
          <Finish
            scene={scene}
            compact={compact}
            open={() => {
              if (scene.periodEnd && live && !scene.ended && !scene.endState)
                open({ kind: "chapter", id: live.id });
              else open({ kind: "checks" });
            }}
            preview={preview}
            smallPier={smallPier}
            canvas={{
              inset: finishInset,
              content: finishContent,
              pier:
                phone || compact ? "compact" : largePier ? "wide" : "standard",
              enlarged,
              enlargedText,
            }}
          />
        </div>
      </div>
      <ChapterStrip
        scene={latestScene}
        level={level}
        openChapter={openChapter}
        zoom={go}
        goHome={goHome}
        atNow={atNow}
        enlargedText={enlargedText}
        trackVisits={trackVisits}
      />
    </section>
  );
}

const noInsets = { top: 0, right: 0, bottom: 0, left: 0 };
