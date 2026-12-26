import { useTranslations } from "#translator";
import type { CSSProperties, ReactNode } from "react";
import type { GoalRoadCanvasProps } from "./goal-road-canvas";
import { roadPath, roadPointBetween, type placeGoalRoad } from "./layout";
import { CanvasActorTile } from "./record-mark";
import { ChapterStation, NextStation } from "./road-parts";
import type { StoryMotion } from "./road-motion";
import type { Chapter, Step } from "./records";
import type { NowCanvasLayout } from "./now-chapter-card";
import css from "./road.module.css";

export function ChaptersRoad({
  scene,
  placement,
  height,
  usable,
  rtl,
  roadMask,
  preview,
  level,
  earlier,
  shown,
  hidden,
  pastWidth,
  pastLength,
  focus,
  setFocus,
  live,
  actor,
  actors,
  next,
  rest,
  now,
  ahead,
  visible,
  rowsVisible,
  nowLayout,
  phone,
  compactCaptions,
  omitCaptions,
  open,
  openChapter,
  dim,
  renderNow,
  children,
}: Pick<
  GoalRoadCanvasProps,
  "scene" | "level" | "actor" | "actors" | "open" | "renderNow"
> & {
  placement: ReturnType<typeof placeGoalRoad>;
  height: number;
  usable: number;
  rtl: boolean;
  roadMask: string;
  preview?: StoryMotion;
  earlier: readonly Chapter[];
  shown: readonly Chapter[];
  hidden: number;
  pastWidth: number;
  pastLength: number;
  focus?: string;
  setFocus: (id: string) => void;
  live?: Chapter;
  next: readonly Step[];
  rest: number;
  now: number;
  ahead: number;
  visible: { left: number; right: number };
  rowsVisible: number;
  nowLayout: NowCanvasLayout;
  phone: boolean;
  compactCaptions: boolean;
  omitCaptions: boolean;
  openChapter: (id: string) => void;
  dim: (ids: string[]) => boolean;
  children?: ReactNode;
}) {
  const t = useTranslations();
  const chapters = level === 1;
  const compactMark = !chapters || phone;
  const { compact, enlarged } = nowLayout;
  const stationStyle = {
    portrait: phone,
    enlarged,
    narrow: compact,
    chapters,
    period: Boolean(scene.periodEnd),
  };
  const nextStyle = { compactMark, enlarged, chapters };
  const {
    initialEmpty,
    starting,
    dropped,
    baseline,
    offset,
    pastPoints,
    nowPoint,
    startPoint,
    dropEnd,
    completed,
    slots,
    nextPoints,
    upcoming,
    visited,
    unseen,
    startX,
    distance,
    arrivalAt,
    chapter,
  } = placement;
  const detail = level === 2;
  const inView = (point: { x: number } | undefined, width = 0) => {
    if (!point) return false;
    const x = rtl ? usable - point.x : point.x;
    return x + width / 2 >= visible.left && x - width / 2 <= visible.right;
  };
  return (
    <>
      <svg
        className={css.curvedRoad}
        width={usable}
        height={height}
        aria-hidden="true"
      >
        <defs>
          <clipPath id={roadMask + "past"}>
            <rect
              x={startX - 5}
              y="0"
              width={distance + 10}
              height={height}
              data-road-reveal=""
              data-road-distance={distance + 10}
            />
          </clipPath>
        </defs>
        <g
          transform={
            rtl ? `translate(${String(usable)},0) scale(-1,1)` : undefined
          }
        >
          {!completed && !dropped && (
            <path
              className={
                preview === "achieved" ? css.routeDone : css.routeAhead
              }
              d={roadPath(upcoming)}
            />
          )}
          {!initialEmpty && !starting && (
            <>
              <path
                className={css.routeDone}
                data-travelled=""
                d={roadPath(visited)}
              />
              <path
                className={css.routeDone}
                data-unseen-road=""
                d={roadPath(unseen)}
                clipPath={"url(#" + roadMask + "past)"}
              />
            </>
          )}
          {dropEnd && (
            <path
              className={css.closingBars}
              data-stop-mark=""
              transform={`translate(${String(dropEnd.x - 2.5)},${String(dropEnd.y)})`}
              d="M-2.5,-11v22m5,-22v22"
            />
          )}
          {scene.reopened &&
            pastPoints.map((point, index) => {
              if (!point.closure) return null;
              const end = pastPoints[index + 1] ?? nowPoint;
              const bar = roadPointBetween(point, end, 0.31);
              return (
                <path
                  key={point.x}
                  className={css.closingBars}
                  transform={`translate(${String(bar.x)},${String(bar.y)}) rotate(${String(bar.angle)})`}
                  d="M-2.5,-11v22m5,-22v22"
                />
              );
            })}
        </g>
      </svg>
      {starting && (
        <div
          className={css.startMark}
          data-road-start=""
          style={
            {
              "--start-x": String(startPoint.x) + "px",
              "--start-y": String(startPoint.y) + "px",
            } as CSSProperties
          }
        >
          <i aria-hidden="true" /> <span>{scene.startLabel}</span>
        </div>
      )}
      {earlier.length > 0 && (
        <div className={css.historical}>
          {earlier.map((chapter, index) => {
            const point = pastPoints[index];
            if (!point) return null;
            const x = rtl ? usable - point.x : point.x;
            if (x < visible.left || x > visible.right) return null;
            return (
              <div key={chapter.id} style={{ gridColumn: index + 1 }}>
                <ChapterStation
                  {...stationStyle}
                  hideCaption={omitCaptions}
                  chapter={chapter}
                  offset={offset(index)}
                  arrival={arrivalAt(index)}
                  small={level !== 1}
                  active={detail && chapter.id === focus}
                  dim={dim(chapter.things.map(({ id }) => id))}
                  open={() => {
                    openChapter(chapter.id);
                  }}
                />
              </div>
            );
          })}
        </div>
      )}
      <div className={css.routeGrid}>
        <div className={css.past}>
          {shown.map((station, at) => {
            const newest = at === shown.length - 1;
            return (
              <div className={css.pastCell} key={station.id}>
                {(!detail || inView(pastPoints[hidden + at], pastWidth)) && (
                  <ChapterStation
                    {...stationStyle}
                    hideCaption={omitCaptions}
                    compactCaption={compactCaptions}
                    chapter={station}
                    offset={offset(hidden + at)}
                    arrival={arrivalAt(hidden + at)}
                    newest={newest}
                    small={level !== 1}
                    active={detail && chapter?.id === station.id}
                    dim={dim(station.things.map(({ id }) => id))}
                    open={() => {
                      openChapter(station.id);
                    }}
                  />
                )}
              </div>
            );
          })}
        </div>
        {live && (!detail || inView(nowPoint, now)) && (
          <div
            className={css.nowPosition}
            data-overview={level !== 1 || undefined}
            data-now-position=""
            style={
              {
                "--now-y": String(offset(pastLength)) + "px",
              } as CSSProperties
            }
          >
            {level !== 1 ? (
              <button
                type="button"
                className={css.overviewNow}
                data-enlarged={enlarged || undefined}
                onClick={() => {
                  setFocus(live.id);
                }}
                data-station-picture=""
                aria-label={
                  detail && chapter?.id === live.id ? live.name : undefined
                }
                data-detail-active={
                  (detail && chapter?.id === live.id) || undefined
                }
              >
                <span className={css.disc}>
                  <CanvasActorTile actor={actor} size={30} />
                </span>
                {(!detail || chapter?.id !== live.id) && (
                  <span className={css.liveStationCaption} data-live-caption="">
                    <strong>
                      {scene.reported ?? t("ui.goalLive.chaptersRoad.now")}
                    </strong>
                    <span className={css.stationName}>{live.name}</span>
                  </span>
                )}
              </button>
            ) : (
              renderNow(live, rowsVisible, nowLayout)
            )}
          </div>
        )}
        {initialEmpty && (
          <p className={css.nothingYet}>
            {t(
              scene.unassigned
                ? "ui.goalLive.chaptersRoad.noAgent"
                : "ui.goalLive.chaptersRoad.noChapters",
            )}
          </p>
        )}
        {(live || scene.steps.length > 0) && (
          <section
            className={css.ahead}
            aria-label={t("ui.goalLive.chaptersRoad.next")}
          >
            <div className={css.nextStations}>
              {next.map(
                (step, index) =>
                  (!detail || inView(nextPoints[index], ahead / slots)) && (
                    <NextStation
                      {...nextStyle}
                      key={step.id}
                      step={step}
                      actor={
                        step.needs
                          ? (actors[step.needs] ?? { name: step.needs })
                          : undefined
                      }
                      open={() => {
                        open({ kind: "step", id: step.id });
                      }}
                      offset={(nextPoints[index]?.y ?? baseline) - baseline}
                      column={index + 1}
                      first={index === 0}
                    />
                  ),
              )}
              {rest > 0 &&
                (!detail || inView(nextPoints.at(-1), ahead / slots)) && (
                  <button
                    type="button"
                    className={css.moreStations}
                    data-canvas=""
                    data-compact-mark={compactMark || undefined}
                    data-enlarged={enlarged || undefined}
                    data-next-piece=""
                    style={
                      {
                        gridColumn: slots,
                        "--station-y":
                          String(
                            (nextPoints.at(-1)?.y ?? baseline) - baseline,
                          ) + "px",
                      } as CSSProperties
                    }
                    onClick={() => {
                      open({ kind: "plan" });
                    }}
                    aria-label={t("ui.goalLive.chaptersRoad.morePlannedLabel", {
                      count: rest,
                    })}
                  >
                    {!next.length && (
                      <strong className={css.nextLabel} aria-hidden="true">
                        {t("ui.goalLive.chaptersRoad.next")}
                      </strong>
                    )}
                    <span className={css.miniDiscs} aria-hidden="true">
                      <i />
                      <i />
                    </span>
                    <strong>
                      {t("ui.goalLive.chaptersRoad.moreCount", { count: rest })}
                    </strong>
                  </button>
                )}
            </div>
          </section>
        )}
      </div>
      {children}
    </>
  );
}
