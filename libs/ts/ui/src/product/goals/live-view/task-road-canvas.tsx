"use client";

import { useTranslations } from "#translator";
import { ArrowRight, ChevronRight } from "lucide-react";
import {
  useCallback,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { Icon } from "../../../icon";
import { useCanvasCamera, type Home } from "../../../patterns/canvas";
import { Button } from "../../../primitives/button";
import { Link } from "../../../primitives/link";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import {
  LiveRoadCamera,
  usePlacedChapters,
  useRoadWindow,
  watchRoadCaptions,
  watchRoadSize,
} from "./live-road-camera";
import { ChapterStrip } from "./chapter-strip";
import { ChildTaskStrip } from "./task-checkpoint";
import { roadPath } from "./layout";
import { ChapterStation } from "./road-parts";
import type { Chapter } from "./records";
import { foldedTaskCaptionWidth, taskRoadLayout } from "./task-road-layout";
import local from "./task-road.module.css";

const insets = { top: 0, right: 0, bottom: 0, left: 0 };
const provisionalSize = { width: 1066, height: 614 };

type Tour = { ids: readonly string[]; index: number };

function insideViewport(rect: DOMRect, region: DOMRect) {
  return (
    rect.width > 0 &&
    rect.height > 0 &&
    rect.left >= region.left - 1 &&
    rect.right <= region.right + 1 &&
    rect.top >= region.top - 1 &&
    rect.bottom <= region.bottom + 1
  );
}

function visibleRect(element: Element, rect: DOMRect, region: DOMRect) {
  if (!insideViewport(rect, region)) return false;
  let { left, right, top, bottom } = rect;
  let mask: Element | undefined;
  for (
    let ancestor: Element | null = element;
    ancestor;
    ancestor = ancestor.parentElement
  ) {
    const style = getComputedStyle(ancestor);
    if (style.opacity === "0") return false;
    if (style.clipPath !== "none" || style.getPropertyValue("clip") !== "auto")
      mask ??= ancestor;
    const clipsX = style.overflowX !== "visible";
    const clipsY = style.overflowY !== "visible";
    if ((!clipsX && !clipsY) || style.display === "contents") continue;
    if (
      style.display === "inline" &&
      ancestor instanceof HTMLElement &&
      ancestor.clientWidth === 0 &&
      ancestor.clientHeight === 0 &&
      !ancestor.matches(
        "audio, button, canvas, embed, iframe, img, input, object, select, textarea, video",
      )
    )
      continue;
    const bounds = ancestor.getBoundingClientRect();
    const scaleX =
      ancestor instanceof HTMLElement && ancestor.offsetWidth
        ? bounds.width / ancestor.offsetWidth
        : 1;
    const scaleY =
      ancestor instanceof HTMLElement && ancestor.offsetHeight
        ? bounds.height / ancestor.offsetHeight
        : 1;
    if (clipsX) {
      const clipLeft = bounds.left + ancestor.clientLeft * scaleX;
      left = Math.max(left, clipLeft);
      right = Math.min(right, clipLeft + ancestor.clientWidth * scaleX);
    }
    if (clipsY) {
      const clipTop = bounds.top + ancestor.clientTop * scaleY;
      top = Math.max(top, clipTop);
      bottom = Math.min(bottom, clipTop + ancestor.clientHeight * scaleY);
    }
    if (left >= right || top >= bottom) return false;
  }
  const clippingAncestor = mask;
  return (
    !clippingAncestor ||
    [0.15, 0.5, 0.85].some((at) =>
      clippingAncestor.contains(
        document.elementFromPoint(
          left + (right - left) * at,
          (top + bottom) / 2,
        ),
      ),
    )
  );
}

function shownTourTarget(target: HTMLElement, viewport: HTMLElement) {
  const region = viewport.getBoundingClientRect();
  const label = target.querySelector(
    "[data-station-name], [data-story-now] h2",
  );
  if (label?.textContent.trim())
    return (
      getComputedStyle(label).visibility === "visible" &&
      visibleRect(label, label.getBoundingClientRect(), region)
    );

  const range = document.createRange();
  const content = document.createTreeWalker(
    label ?? target,
    NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT,
    {
      acceptNode(node) {
        if (!(node instanceof Element)) return NodeFilter.FILTER_ACCEPT;
        const style = getComputedStyle(node);
        if (style.display === "none" || style.opacity === "0")
          return NodeFilter.FILTER_REJECT;
        return node.hasChildNodes()
          ? NodeFilter.FILTER_SKIP
          : NodeFilter.FILTER_ACCEPT;
      },
    },
  );
  for (let node = content.nextNode(); node; node = content.nextNode()) {
    if (node instanceof Element) {
      const style = getComputedStyle(node);
      const hasVisibleContent =
        node instanceof SVGGeometryElement ||
        node.matches(
          "audio, button, canvas, embed, hr, iframe, img, input, object, select, textarea, use, video",
        ) ||
        style.backgroundColor !== "rgba(0, 0, 0, 0)" ||
        style.backgroundImage !== "none" ||
        style.boxShadow !== "none";
      if (
        hasVisibleContent &&
        style.visibility === "visible" &&
        visibleRect(node, node.getBoundingClientRect(), region)
      )
        return true;
    } else if (
      node.textContent?.trim() &&
      node.parentElement &&
      getComputedStyle(node.parentElement).visibility === "visible"
    ) {
      range.selectNodeContents(node);
      const parent = node.parentElement;
      if (
        [...range.getClientRects()].some((rect) =>
          visibleRect(parent, rect, region),
        )
      )
        return true;
    }
  }
  return false;
}

export interface TaskRoadCanvasProps {
  chapters: readonly Chapter[];
  level: 0 | 1 | 2;
  fullScreen?: boolean;
  panelOpen?: boolean;
  chapterId?: string;
  terminal?: "done" | "failed" | "canceled";
  beforeFirst?: boolean;
  review?: boolean;
  hasFiles: boolean;
  newCheckpoints: number;
  shortcuts: boolean;
  requestBar?: ReactNode;
  updateReceipt?: ReactNode;
  now: (incoming: boolean, chapter: Chapter) => ReactNode;
  shelf: ReactNode;
  childTasks: readonly {
    id: string;
    chapter: string;
    title: string;
    headline: string;
    status: string;
  }[];
  onChild: (id: string) => void;
  onChildren: (chapterId: string) => void;
  detail: (chapter: Chapter, compact: boolean) => ReactNode;
  tally: (chapterId: string) => string;
  onZoom: (zoom: 0 | 1 | 2) => void;
  onChapter: (id?: string) => void;
  onOutline: () => void;
  onFiles: () => void;
  onMarkSeen?: () => void;
}

export function TaskRoadCanvas({
  chapters,
  level,
  fullScreen = false,
  panelOpen,
  chapterId,
  terminal,
  beforeFirst,
  review,
  hasFiles,
  newCheckpoints,
  shortcuts,
  requestBar,
  updateReceipt,
  now,
  shelf,
  childTasks,
  onChild,
  onChildren,
  detail,
  tally,
  onZoom,
  onChapter,
  onOutline,
  onFiles,
  onMarkSeen,
}: TaskRoadCanvasProps) {
  const t = useTranslations();
  const frame = useRef<HTMLDivElement>(null);
  const worldNode = useRef<HTMLDivElement>(null);
  const detailFrame = useRef<HTMLDivElement>(null);
  const receipt = useRef<HTMLDivElement>(null);
  const hasReceipt = Boolean(updateReceipt);
  const { visible, measure: measureWindow } = useRoadWindow();
  const root = useRef<HTMLElement>(null);
  const next = useRef<HTMLButtonElement>(null);
  const [measuredSize, setSize] = useState<typeof provisionalSize>();
  const size = measuredSize ?? provisionalSize;
  const wasFullScreen = useRef(fullScreen);
  const readingPlace = useRef<{
    width: number;
    height: number;
    x: number;
    y: number;
    s: number;
    level: number;
    chapterId?: string;
  }>(undefined);
  const [tour, setTour] = useState<Tour>();
  const [presented, setPresented] = useState<Tour>();
  const [parked, setParked] = useState(false);
  const reachedChapters = useRef(false);
  const focusStep = useRef(false);
  const seen = useRef<Tour>(undefined);
  const returnToNow = useRef(false);
  const tourTarget = useRef<HTMLDivElement>(null);
  const hasChildren = childTasks.length > 0;
  const arrivals = Math.min(newCheckpoints, chapters.length);
  const [following, follow] = useState(!chapterId);
  const followingRef = useRef(!chapterId);
  const [focusedLevel, setFocusedLevel] = useState<number>();
  const { placed, keepPlaces } = usePlacedChapters(
    chapters,
    !following || focusedLevel === level,
  );
  const unplacedAddress =
    keepPlaces &&
    chapters.some(({ id }) => id === chapterId) &&
    !placed.some(({ id }) => id === chapterId);
  const [placement, setPlacement] = useState({ hasChildren, arrivals });
  if (
    !keepPlaces &&
    (placement.hasChildren !== hasChildren || placement.arrivals !== arrivals)
  )
    setPlacement({ hasChildren, arrivals });
  const layoutChapters = keepPlaces ? placed : chapters;
  const layoutNewest = layoutChapters.at(-1);
  const active = chapters.find(({ id }) => id === chapterId) ?? layoutNewest;
  const opening =
    level === 2 && chapterId !== layoutNewest?.id ? chapterId : undefined;
  const addressedOpening = useRef({
    initial: opening,
    placed: undefined as string | undefined,
  });
  const earlierDetail = Boolean(opening);
  const layoutChildren = keepPlaces ? placement.hasChildren : hasChildren;
  const layoutArrivals = keepPlaces ? placement.arrivals : arrivals;
  const firstUnread = chapters.length - arrivals;
  const recent = arrivals > 0 ? chapters.slice(firstUnread) : [];
  const sameUnread =
    tour?.ids.length === recent.length &&
    recent.every(({ id }, index) => id === tour.ids[index]);
  const stepping = sameUnread ? recent[tour.index] : undefined;
  const tourCount = tour?.ids.length ?? 0;
  const touring = tourCount > 0;
  const ready = Boolean(
    tour && presented === tour && stepping && level === 1 && !parked,
  );
  const layouts = useMemo(
    () =>
      ([0, 1, 2] as const).map((zoom) =>
        taskRoadLayout(
          layoutChapters,
          zoom,
          size.width,
          size.height,
          layoutChildren,
          layoutArrivals > 0,
          earlierDetail,
          tourCount,
        ),
      ),
    [
      layoutChapters,
      size,
      layoutChildren,
      layoutArrivals,
      earlierDetail,
      tourCount,
    ],
  );
  const planes = useMemo(() => layouts.map(({ plane }) => plane), [layouts]);
  const story =
    layouts[level] ??
    taskRoadLayout(
      layoutChapters,
      level,
      size.width,
      size.height,
      layoutChildren,
      layoutArrivals > 0,
      earlierDetail,
      tourCount,
    );
  const home = useMemo<Home>(
    () => ({
      span: layoutNewest?.id ?? "finish",
      open: opening,
      at: 0.52,
      flush: story.narrow ? undefined : "finish",
      snap: !story.narrow && level !== 2 && !layoutArrivals,
    }),
    [layoutNewest?.id, level, layoutArrivals, story.narrow, opening],
  );
  const strip = useMemo(
    () => ({
      chapters,
      steps: [],
      checks: [],
      startLabel: t("ui.goalLive.taskRoad.start"),
      lastSeenChapterId: chapters.at(-1 - arrivals)?.id,
    }),
    [chapters, arrivals, t],
  );

  const { stage, world, camera, atNow } = useCanvasCamera({
    planes,
    home,
    level,
    insets,
    shortcuts,
    live: home.span,
    onLevel: (value) => {
      if (value === 0 || value === 1 || value === 2) onZoom(value);
    },
    onNow: () => {
      setTour(undefined);
      resumeFollowing();
      onChapter(undefined);
    },
    onAtNowChange: (visible) => {
      if (!visible) browse();
    },
    onFrame: (current) => {
      if (level !== 0 || panelOpen) measureWindow(current);
      const element = worldNode.current;
      const scale = String(current.s);
      if (
        element &&
        element.style.getPropertyValue("--task-camera-scale") !== scale
      )
        element.style.setProperty("--task-camera-scale", scale);
    },
  });
  const bindWorld = useCallback(
    (node: HTMLDivElement | null) => {
      worldNode.current = node;
      world(node);
    },
    [world],
  );

  useLayoutEffect(() => {
    const current = camera.current;
    if (!current) return;
    if (!wasFullScreen.current && fullScreen) {
      readingPlace.current = {
        ...size,
        x: current.x,
        y: current.y,
        s: current.s,
        level,
        chapterId,
      };
    }
    wasFullScreen.current = fullScreen;
    const place = readingPlace.current;
    if (fullScreen || !place) return;
    if (level !== place.level || chapterId !== place.chapterId) {
      readingPlace.current = undefined;
      return;
    }
    const node = frame.current;
    if (size.width !== node?.clientWidth || size.height !== node.clientHeight)
      return;
    readingPlace.current = undefined;
    current.restorePlace({
      x: place.x + (size.width - place.width) / 2,
      y: place.y + (size.height - place.height) / 2,
      s: place.s,
    });
  }, [camera, chapterId, fullScreen, level, size]);

  function browse() {
    if (!followingRef.current) return;
    followingRef.current = false;
    follow(false);
  }

  const resumeFollowing = useCallback(() => {
    followingRef.current = true;
    follow(true);
    setFocusedLevel(undefined);
  }, []);

  useLayoutEffect(() => {
    if (unplacedAddress) resumeFollowing();
  }, [resumeFollowing, unplacedAddress]);

  const holdingPlaces = useRef(keepPlaces);
  useLayoutEffect(() => {
    const wasKeeping = holdingPlaces.current;
    holdingPlaces.current = keepPlaces;
    if (wasKeeping && !keepPlaces && following && !opening)
      camera.current?.now();
  }, [camera, keepPlaces, following, opening]);

  useLayoutEffect(() => {
    const node = frame.current;
    const view = root.current;
    if (!node || !view) return;
    let frameRequest = 0;
    const after = receipt.current;
    const bottomInset = fullScreen ? 51 : 39;
    const measure = () => {
      if (frameRequest) return;
      frameRequest = requestAnimationFrame(() => {
        frameRequest = 0;
        const top = view.getBoundingClientRect().top;
        const width = node.clientWidth;
        const minHeight = width < 520 ? 620 : 375;
        const receiptHeight = after?.getBoundingClientRect().height ?? 0;
        const stageHeight = Math.max(
          minHeight,
          Math.floor(innerHeight - top - bottomInset - receiptHeight),
        );
        const blockSize = `${String(stageHeight)}px`;
        if (view.style.getPropertyValue("--task-stage-height") !== blockSize) {
          view.style.setProperty("--task-stage-height", blockSize);
          measure();
          return;
        }
        const height = node.clientHeight;
        setSize((last) =>
          width === last?.width && height === last.height
            ? last
            : { width, height },
        );
      });
    };
    const stop = watchRoadSize(after ? [node, after] : [node], measure);
    measure();
    return () => {
      stop();
      cancelAnimationFrame(frameRequest);
    };
  }, [fullScreen, hasReceipt]);

  useLayoutEffect(() => {
    const node = root.current;
    if (node)
      return watchRoadCaptions(
        node,
        Boolean(panelOpen),
        camera.current ?? undefined,
      );
  }, [camera, panelOpen, story.shown, visible]);

  useLayoutEffect(() => {
    const address = addressedOpening.current;
    if (!opening) {
      address.initial = undefined;
      address.placed = undefined;
      return;
    }
    if (opening !== address.initial) address.initial = undefined;
    const view = camera.current;
    const anchor = detailFrame.current;
    const viewport = frame.current;
    if (
      !view ||
      !anchor ||
      !viewport ||
      !measuredSize ||
      unplacedAddress ||
      address.placed === opening
    )
      return;
    const place = () => {
      if (
        Math.round(view.view.w) !== measuredSize.width ||
        Math.round(view.view.h) !== measuredSize.height
      )
        return false;
      const at =
        (anchor.offsetLeft + anchor.offsetWidth / 2 - 16) / view.view.w;
      const position = Math.min(at, 0.5);
      address.placed = opening;
      if (address.initial === opening) {
        address.initial = undefined;
        if (!view.touched)
          view.restorePlace(
            view.homePlace(view.level, { span: opening, at: position }),
          );
      } else {
        view.toSpan(opening, position);
      }
      return true;
    };
    if (place()) return;
    const observer = new ResizeObserver(() => {
      if (place()) observer.disconnect();
    });
    observer.observe(viewport);
    return () => {
      observer.disconnect();
    };
  }, [camera, measuredSize, opening, unplacedAddress]);

  useLayoutEffect(() => {
    if (!tour) return;
    if (!sameUnread || (level !== 1 && reachedChapters.current)) {
      setTour(undefined);
      return;
    }
    if (level === 1) reachedChapters.current = true;
    if (focusStep.current) {
      focusStep.current = false;
      next.current?.focus({ preventScroll: true });
    }
  }, [level, sameUnread, tour]);

  useLayoutEffect(() => {
    if (!touring) return;
    const node = root.current;
    const scope = node?.closest("[data-task-canvas-scope]");
    if (!node || !scope) return;
    const sync = () => {
      const hidden = Boolean(node.closest("[inert]"));
      if (hidden) camera.current?.stop();
      setParked(hidden);
    };
    sync();
    const observer = new MutationObserver(sync);
    observer.observe(scope, {
      attributes: true,
      attributeFilter: ["data-outlined"],
    });
    return () => {
      observer.disconnect();
      setParked(false);
    };
  }, [camera, touring]);

  const targetId = stepping?.id;
  useLayoutEffect(() => {
    if (
      level !== 1 ||
      !tour ||
      !targetId ||
      !measuredSize ||
      keepPlaces ||
      parked ||
      root.current?.closest("[inert]") ||
      seen.current === tour
    )
      return;
    const target = tourTarget.current;
    const world = worldNode.current;
    const viewport = frame.current;
    const current = camera.current;
    if (!target || !world || !viewport || !current) return;
    let sample = 0;
    const queueSample = () => {
      if (sample) return;
      sample = requestAnimationFrame(() => {
        sample = 0;
        if (target.closest("[inert]") || !shownTourTarget(target, viewport))
          return;
        stopSampling();
        seen.current = tour;
        setPresented(tour);
      });
    };
    const observer = new MutationObserver(queueSample);
    observer.observe(world, { attributes: true, attributeFilter: ["style"] });
    observer.observe(target, {
      attributes: true,
      subtree: true,
      childList: true,
      characterData: true,
    });
    const geometry = new ResizeObserver(queueSample);
    geometry.observe(viewport);
    const targetBox =
      getComputedStyle(target).display === "contents"
        ? target.parentElement
        : target;
    if (targetBox) geometry.observe(targetBox);
    const motionEvents = [
      "animationend",
      "animationcancel",
      "transitionend",
      "transitioncancel",
    ];
    const sampleAfterMotion = (event: Event) => {
      const source = event.target;
      if (
        source instanceof Element &&
        (target.contains(source) || source.contains(target))
      )
        queueSample();
    };
    for (const type of motionEvents)
      document.addEventListener(type, sampleAfterMotion, true);
    function stopSampling() {
      observer.disconnect();
      geometry.disconnect();
      cancelAnimationFrame(sample);
      for (const type of motionEvents)
        document.removeEventListener(type, sampleAfterMotion, true);
    }
    current.stepToSpan(targetId);
    queueSample();
    return stopSampling;
  }, [camera, keepPlaces, level, measuredSize, parked, targetId, tour]);

  useLayoutEffect(() => {
    if (tour || !returnToNow.current) return;
    returnToNow.current = false;
    camera.current?.stepToSpan(home.span);
    root.current
      ?.querySelector<HTMLButtonElement>("[data-story-now] button")
      ?.focus({ preventScroll: true });
  }, [camera, home.span, tour]);

  function select(id: string) {
    setTour(undefined);
    if (!layoutChapters.some((chapter) => chapter.id === id)) resumeFollowing();
    onChapter(id);
  }
  function zoom(value: number) {
    setTour(undefined);
    camera.current?.toLevel(value);
  }
  function advance() {
    if (!tour || !ready) return;
    if (tour.index + 1 < tour.ids.length)
      setTour({ ...tour, index: tour.index + 1 });
    else {
      returnToNow.current = true;
      setTour(undefined);
      resumeFollowing();
      onMarkSeen?.();
    }
  }

  const end = terminal
    ? { x: story.finish.x - story.shelfWidth / 2 - 16, y: story.finish.y }
    : story.finish;
  const { w: width, h: height } = story.plane.box;
  const mark =
    terminal === "failed"
      ? `M${String(end.x - 5)},${String(end.y - 17)}v10m0,14v10M${String(end.x + 5)},${String(end.y - 17)}v10m0,14v10`
      : `M${String(end.x - 5)},${String(end.y - 17)}v34M${String(end.x + 5)},${String(end.y - 17)}v34`;
  const olderCount = layoutChapters.length - story.shown.length;
  const childrenByChapter = new Map<string, (typeof childTasks)[number][]>();
  for (const child of childTasks) {
    const siblings = childrenByChapter.get(child.chapter) ?? [];
    siblings.push(child);
    childrenByChapter.set(child.chapter, siblings);
  }
  const currentChildren = layoutNewest
    ? (childrenByChapter.get(layoutNewest.id) ?? [])
    : [];
  const visibleChildren = currentChildren.slice(0, height < 430 ? 0 : 3);
  const moreChildren = currentChildren.length - visibleChildren.length;
  const childStrips = layoutNewest && currentChildren.length > 0 && (
    <section
      className={local.childList}
      aria-label={t("ui.goalLive.taskRoad.childTasksLabel")}
    >
      {visibleChildren.map((child) => (
        <ChildTaskStrip
          key={child.id}
          {...child}
          onOpen={() => {
            onChild(child.id);
          }}
        />
      ))}
      {moreChildren > 0 && (
        <Link
          className={local.childMore}
          variant="inline"
          render={<button type="button" />}
          onClick={() => {
            onChildren(layoutNewest.id);
          }}
        >
          {visibleChildren.length
            ? t("ui.goalLive.taskRoad.moreCount", { count: moreChildren })
            : t("ui.goalLive.taskRoad.childTasksCount", {
                count: moreChildren,
              })}{" "}
          <Icon icon={ChevronRight} />
        </Link>
      )}
    </section>
  );
  const shownIds = new Set(story.shown.map(({ chapter }) => chapter.id));
  const olderChildCount = childTasks.filter(
    ({ chapter }) => !shownIds.has(chapter),
  ).length;
  const captionSpace =
    story.group && story.compact
      ? 96
      : Math.min(171 * story.scale, story.nowWidth * 0.55);
  const detailBottom = Math.max(90, size.height - (story.roadY - 38));
  const earliest = story.group && {
    id: "earlier",
    name: t("ui.goalLive.taskRoad.earlierChaptersCount", { count: olderCount }),
    dates: "",
    things: [],
    tasksDone: 0,
    notes: 0,
  };

  return (
    <>
      <section
        className={local.stage}
        ref={root}
        data-live-stage=""
        style={{ "--task-scene-scale": story.scale } as CSSProperties}
        data-level={level}
        data-measuring={(opening && !measuredSize) || undefined}
        data-with-panel={panelOpen || undefined}
      >
        <div className={local.request}>{requestBar}</div>
        <div className={local.viewport} ref={frame}>
          <LiveRoadCamera
            kind="task"
            className={local.camera}
            stageRef={stage}
            worldRef={bindWorld}
            camera={camera}
            shortcuts={shortcuts}
            onStationFocus={(focused) => {
              setFocusedLevel(focused ? level : undefined);
            }}
            onBrowse={browse}
          >
            <svg
              className={local.road}
              width={width}
              height={height}
              aria-hidden="true"
            >
              <path d={story.path} data-future={beforeFirst || undefined} />
              <path
                d={roadPath([story.latest, end])}
                data-future={(!terminal && !review) || undefined}
              />
              {terminal && <path className={local.closing} d={mark} />}
              {terminal === "canceled" && (
                <path
                  className={local.closing}
                  d={`M${String(end.x - 17)},${String(end.y + 10)}l34,-20`}
                />
              )}
            </svg>
            {beforeFirst && (
              <span
                className={local.start}
                style={{ left: story.start.x, top: story.start.y }}
              >
                {t("ui.goalLive.taskRoad.start")}
              </span>
            )}
            {earliest && story.group && (
              <div
                className={local.station}
                style={{ left: story.group.x, top: story.group.y, width: 131 }}
              >
                <ChapterStation
                  chapter={earliest}
                  open={onOutline}
                  small
                  offset={-13}
                  task={{
                    kind: "earlier",
                    count: olderChildCount
                      ? t("ui.goalLive.taskRoad.childTasksCount", {
                          count: olderChildCount,
                        })
                      : undefined,
                  }}
                />
              </div>
            )}
            {story.shown.map(({ x, y, chapter, index }) => {
              const latest = chapter.id === layoutNewest?.id;
              if (
                (latest && level === 1) ||
                beforeFirst ||
                (level === 2 && (x < visible.left || x > visible.right))
              )
                return null;
              const dense =
                !story.group &&
                index < layoutChapters.length - layoutArrivals &&
                layoutChapters.length > 10 &&
                index < layoutChapters.length - (level === 0 ? 3 : 2);
              const captionWidth = story.foldedChapters
                ? Math.min(
                    captionSpace,
                    foldedTaskCaptionWidth(story.latest.x, story.nowWidth, x),
                  )
                : captionSpace;
              return (
                <div
                  key={chapter.id}
                  ref={targetId === chapter.id ? tourTarget : undefined}
                  className={local.station}
                  style={
                    {
                      left: x,
                      top: y,
                      width: captionWidth,
                      "--task-caption-width": `${String(captionWidth)}px`,
                    } as CSSProperties
                  }
                  data-active={stepping?.id === chapter.id || undefined}
                >
                  <ChapterStation
                    chapter={chapter}
                    open={() => {
                      select(chapter.id);
                    }}
                    small={level === 0 || dense}
                    compactCaption={Boolean(story.group) && story.compact}
                    hideCaption={dense || captionWidth < 40}
                    active={level === 2 && chapter.id === active?.id}
                    offset={
                      (
                        story.group && level === 1
                          ? index === layoutChapters.length - 2
                          : level === 0
                            ? index % 2 === 0
                            : level === 1 && y <= story.roadY
                      )
                        ? -13
                        : 0
                    }
                    task={{
                      kind: latest
                        ? terminal
                          ? "closed"
                          : "current"
                        : dense
                          ? "dense-checkpoint"
                          : "checkpoint",
                      incoming: index >= firstUnread,
                      count: tally(chapter.id),
                    }}
                  />
                </div>
              );
            })}
            {level === 1 &&
              story.shown.map(({ chapter, x, y }) => {
                const count =
                  chapter.id === layoutNewest?.id
                    ? 0
                    : (childrenByChapter.get(chapter.id)?.length ?? 0);
                return (
                  count > 0 && (
                    <div
                      key={chapter.id}
                      className={local.priorChildren}
                      style={{ left: x, top: y + 86 }}
                    >
                      <Button
                        variant="secondary"
                        size="page-action"
                        density="compact"
                        trailingIcon={ChevronRight}
                        onClick={() => {
                          onChildren(chapter.id);
                        }}
                      >
                        {t("ui.goalLive.taskRoad.childTasksCount", { count })}
                      </Button>
                    </div>
                  )
                );
              })}
            {level === 1 && layoutNewest && (
              <div
                className={local.now}
                style={{
                  left: story.latest.x,
                  top: story.latest.y,
                  width: story.nowWidth,
                }}
              >
                <div
                  ref={targetId === layoutNewest.id ? tourTarget : undefined}
                  style={{ display: "contents" }}
                >
                  {now(layoutChapters.length - 1 >= firstUnread, layoutNewest)}
                </div>
                {visibleChildren.length > 0 && (
                  <div className={local.children}>{childStrips}</div>
                )}
              </div>
            )}
            {level !== 2 && (
              <div
                className={local.shelf}
                style={{
                  left: story.finish.x,
                  top: story.finish.y,
                  width: Math.min(story.shelfWidth, 276 * story.scale),
                }}
              >
                {shelf}
              </div>
            )}
            {level === 1 && visibleChildren.length === 0 && childStrips && (
              <div
                className={local.shortChildren}
                style={{
                  left: story.latest.x,
                  top: Math.min(height - 34, story.latest.y + 130),
                  width: story.nowWidth,
                }}
              >
                {childStrips}
              </div>
            )}
          </LiveRoadCamera>
          {level === 2 && active && (
            <div
              className={local.detail}
              ref={detailFrame}
              style={
                {
                  "--detail-bottom": `${String(detailBottom)}px`,
                  "--detail-width": `${String(story.detailWidth)}px`,
                } as CSSProperties
              }
            >
              {detail(active, story.short)}
            </div>
          )}
          {level === 2 && hasFiles && (
            <Button
              className={local.latestFiles}
              size="page-action"
              density="compact"
              trailingIcon={ChevronRight}
              onClick={onFiles}
            >
              {t("ui.goalLive.taskRoad.latestFiles")}
            </Button>
          )}
        </div>
        <ChapterStrip
          scene={strip}
          level={level}
          openChapter={select}
          zoom={zoom}
          goHome={() => {
            resumeFollowing();
            onChapter(undefined);
            camera.current?.now();
          }}
          atNow={(!keepPlaces && atNow) || touring}
          enlargedText={false}
          trackVisits={arrivals > 0}
          task={{
            active: stepping?.id ?? active?.id,
            arrivals: arrivals > 0 && (
              <div
                className={local.arrivals}
                aria-label={t("ui.goalLive.taskRoad.newCheckpoints")}
                role="group"
              >
                {!tour ? (
                  <Button
                    size="touch"
                    density="compact"
                    variant="ghost"
                    trailingIcon={ArrowRight}
                    onClick={() => {
                      resumeFollowing();
                      reachedChapters.current = level === 1;
                      focusStep.current = true;
                      setTour({ ids: recent.map(({ id }) => id), index: 0 });
                      if (level !== 1) camera.current?.toLevel(1);
                    }}
                  >
                    {t.rich("ui.goalLive.taskRoad.stepThrough", {
                      count: arrivals,
                      badge: (chunks) => (
                        <span className={local.arrivalCount}>{chunks}</span>
                      ),
                    })}
                  </Button>
                ) : (
                  <>
                    <Button
                      size="page-action"
                      density="compact"
                      variant="ghost"
                      disabled={!ready || tour.index === 0}
                      focusableWhenDisabled={tour.index > 0}
                      onClick={() => {
                        if (ready) setTour({ ...tour, index: tour.index - 1 });
                      }}
                    >
                      {t("ui.goalLive.taskRoad.previous")}
                    </Button>
                    <span data-arrival-step="" role="status" aria-live="polite">
                      {t("ui.goalLive.taskRoad.stepPosition", {
                        position: tour.index + 1,
                        total: tour.ids.length,
                      })}
                      <VisuallyHidden> · {stepping?.name}</VisuallyHidden>
                    </span>
                    <Button
                      ref={next}
                      size="page-action"
                      density="compact"
                      variant="ghost"
                      trailingIcon={ArrowRight}
                      disabled={!ready}
                      focusableWhenDisabled
                      onClick={advance}
                    >
                      {t(
                        tour.index + 1 < tour.ids.length
                          ? "ui.goalLive.taskRoad.next"
                          : "ui.goalLive.taskRoad.done",
                      )}
                    </Button>
                  </>
                )}
              </div>
            ),
          }}
        />
      </section>
      {hasReceipt && (
        <div className={local.updateReceipt} ref={receipt}>
          {updateReceipt}
        </div>
      )}
    </>
  );
}
