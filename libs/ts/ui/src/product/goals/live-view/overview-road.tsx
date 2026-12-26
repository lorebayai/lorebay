import { useTranslations } from "#translator";
import type { CSSProperties } from "react";
import { Ellipsis } from "lucide-react";
import type { GoalRoadCanvasProps } from "./goal-road-canvas";
import { roadPath, type placeGoalRoad } from "./layout";
import { overviewPeriodLines, type overviewLayout } from "./overview-layout";
import { CanvasActorTile, RecordMark } from "./record-mark";
import { ChapterMark, stepSymbol } from "./road-parts";
import type { StoryMotion } from "./road-motion";
import { StationGlyph } from "./station-art";
import css from "./road.module.css";

export function OverviewRoad({
  overview,
  period,
  placement,
  height,
  usable,
  rtl,
  roadMask,
  preview,
  overviewScale,
  enlarged,
  actor,
  actors,
  open,
  openEarlier,
  openChapter,
  expand,
}: Pick<GoalRoadCanvasProps, "actor" | "actors" | "open" | "openEarlier"> & {
  overview: ReturnType<typeof overviewLayout>;
  period: boolean;
  placement: ReturnType<typeof placeGoalRoad>;
  height: number;
  usable: number;
  rtl: boolean;
  roadMask: string;
  preview?: StoryMotion;
  overviewScale: number;
  enlarged: boolean;
  openChapter: (id: string) => void;
  expand: () => void;
}) {
  const t = useTranslations();
  const {
    completed,
    dropped,
    stopPoint,
    overviewDone,
    overviewAhead,
    overviewLastRead,
    overviewStartX,
    overviewDistance,
    lastTravelled,
  } = placement;
  const overviewReveal =
    preview === "catch-up" && overviewLastRead < lastTravelled;
  return (
    <div className={css.overviewRoad} data-overview-road="">
      <svg
        className={css.curvedRoad}
        width={usable}
        height={height}
        aria-hidden="true"
      >
        {overviewReveal && (
          <defs>
            <clipPath id={roadMask + "overview"}>
              <rect
                x={overviewStartX - 5}
                y="0"
                width={overviewDistance + 10}
                height={height}
                data-road-reveal=""
                data-road-distance={overviewDistance + 10}
              />
            </clipPath>
          </defs>
        )}
        <g
          transform={
            rtl ? `translate(${String(usable)},0) scale(-1,1)` : undefined
          }
        >
          <path
            className={css.routeDone}
            d={roadPath(
              overviewReveal
                ? overviewDone.slice(0, overviewLastRead + 1)
                : overviewDone,
            )}
          />
          {overviewReveal && (
            <path
              className={css.routeDone}
              data-unseen-road=""
              d={roadPath(overviewDone.slice(overviewLastRead))}
              clipPath={"url(#" + roadMask + "overview)"}
            />
          )}
          {!completed && !dropped && (
            <path
              className={
                preview === "achieved" ? css.routeDone : css.routeAhead
              }
              d={roadPath(overviewAhead)}
            />
          )}
          {stopPoint && (
            <path
              className={css.closingBars}
              data-stop-mark=""
              transform={`translate(${String(stopPoint.x)},${String(stopPoint.y)})`}
              d="M-2.5,-11v22m5,-22v22"
            />
          )}
        </g>
      </svg>
      {overview.map(({ stop, w, x, y, above }, index) => {
        const live = stop.kind === "now";
        const periodLines =
          period && stop.chapter
            ? overviewPeriodLines(t, stop.chapter)
            : undefined;
        const props = {
          className: css.overviewStop,
          style: {
            insetInlineStart: x,
            top: y,
            width: w,
          } as CSSProperties,
          "data-kind": stop.kind,
          "data-above": above || undefined,
        };
        const words = (
          <span
            data-overview-caption=""
            data-live-caption={live ? "" : undefined}
            data-station-caption={live ? undefined : ""}
            data-period={Boolean(periodLines) || undefined}
            className={css.overviewCaption}
          >
            {live && <small>{t("ui.goalLive.overviewRoad.now")}</small>}
            {(stop.kind === "step" || stop.kind === "more") &&
              !overview
                .slice(0, index)
                .some(({ stop }) => stop.kind === "step") && (
                <small>{t("ui.goalLive.overviewRoad.next")}</small>
              )}
            <strong>{stop.title}</strong>
            {stop.tally && <small>{stop.tally}</small>}
            {periodLines &&
              Object.entries(periodLines).map(([fact, line]) => (
                <small key={fact}>{line}</small>
              ))}
          </span>
        );
        if (stop.kind === "start")
          return (
            <div key="start" {...props} data-road-start="">
              <i className={css.overviewMark} />
              {words}
            </div>
          );
        return (
          <button
            key={stop.chapter?.id ?? stop.step?.id ?? stop.kind}
            type="button"
            {...props}
            data-story-chapter={
              stop.kind === "chapter" ? stop.chapter?.id : undefined
            }
            data-station-arrival={
              overviewReveal &&
              stop.kind === "chapter" &&
              index > overviewLastRead
                ? Math.min(300, 300 * ((x - overviewStartX) / overviewDistance))
                : undefined
            }
            data-now-position={live || undefined}
            data-next-piece={
              stop.kind === "step" || stop.kind === "more" || undefined
            }
            data-story-next={stop.step?.id}
            data-overview-earlier={stop.kind === "earlier" || undefined}
            data-overview-more={stop.kind === "more" || undefined}
            onClick={() => {
              if (stop.kind === "earlier") openEarlier();
              else if (stop.kind === "now") expand();
              else if (stop.chapter) openChapter(stop.chapter.id);
              else if (stop.step) open({ kind: "step", id: stop.step.id });
              else open({ kind: "plan" });
            }}
          >
            <span className={css.overviewMark} data-station-picture="">
              {stop.kind === "now" ? (
                <CanvasActorTile actor={actor} size={32 * overviewScale} />
              ) : stop.chapter ? (
                <ChapterMark chapter={stop.chapter} />
              ) : stop.step ? (
                stop.step.needs ? (
                  <RecordMark
                    actor={
                      actors[stop.step.needs] ?? {
                        name: stop.step.needs,
                      }
                    }
                    size={enlarged ? "md" : "sm"}
                  />
                ) : (
                  <StationGlyph kind={stepSymbol(stop.step)} />
                )
              ) : (
                <Ellipsis size={16} />
              )}
            </span>
            {words}
          </button>
        );
      })}
    </div>
  );
}
