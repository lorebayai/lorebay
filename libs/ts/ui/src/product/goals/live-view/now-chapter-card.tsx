import { useTranslations } from "#translator";
import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import css from "./road.module.css";

export type NowCanvasLayout = Readonly<{
  short: boolean;
  compact: boolean;
  enlarged: boolean;
  enlargedText: boolean;
}>;

export function NowChapterCard({
  title,
  label,
  onOpen,
  groups = [],
  more,
  outline,
  canvas,
  taskCheckpoint,
  children,
}: {
  title?: string;
  label?: string;
  onOpen?: () => void;
  groups?: readonly { id?: string; title: string; rows: ReactNode }[];
  more?: { count: number; open: () => void };
  outline?: boolean;
  canvas?: NowCanvasLayout;
  taskCheckpoint?: { incoming: boolean };
  children?: ReactNode;
}) {
  const t = useTranslations();
  return (
    <article
      className={css.now}
      data-outline={outline || undefined}
      data-canvas={canvas ? "" : undefined}
      data-short={canvas?.short || undefined}
      data-compact={canvas?.compact || undefined}
      data-enlarged={canvas?.enlarged || undefined}
      data-enlarged-text={canvas?.enlargedText || undefined}
      data-task-checkpoint={taskCheckpoint ? "" : undefined}
      data-new-checkpoint={taskCheckpoint?.incoming || undefined}
      data-story-box=""
      data-story-now=""
    >
      {title && (
        <div className={css.nowHead}>
          {onOpen && (
            <button type="button" className={css.nowLabel} onClick={onOpen}>
              {label ?? t("ui.goalLive.nowCard.now")}{" "}
              <Icon icon={ChevronRight} />
              {taskCheckpoint?.incoming && (
                <span className={css.checkpointNew}>
                  {t("ui.goalLive.nowCard.new")}
                </span>
              )}
            </button>
          )}
          <h2 className="story-motion-title">{title}</h2>
        </div>
      )}
      {groups.map(({ id, title: groupTitle, rows }) => (
        <div className={css.nowGroup} key={id ?? groupTitle}>
          <h3>{groupTitle}</h3>
          {rows}
        </div>
      ))}
      {children}
      {more && (
        <button type="button" className={css.smallMore} onClick={more.open}>
          {t("ui.goalLive.nowCard.more", { count: more.count })}{" "}
          <Icon icon={ChevronRight} />
        </button>
      )}
    </article>
  );
}
