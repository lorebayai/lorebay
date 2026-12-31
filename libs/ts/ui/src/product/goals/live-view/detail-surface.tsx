import { ChevronRight } from "lucide-react";
import type { ComponentProps, ReactNode, Ref } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { FileThumbnail } from "../../files/file-thumbnail";
import { IconButton } from "../../../primitives/icon-button";
import { Link } from "../../../primitives/link";
import { cx } from "../../../styles/cx";
import {
  CanvasActorTile,
  RecordHarness,
  RecordMark,
  type RoadActor,
} from "./record-mark";
import type { Thing } from "./records";
import { Pip } from "./road-parts";
import { StationGlyph } from "./station-art";
import css from "./chapter-detail.module.css";

export function DetailSurface({
  className,
  children,
  heading,
  headingRef,
  columns,
  columnsRef,
  compact,
  variant,
  ...props
}: ComponentProps<"article"> & {
  compact?: boolean;
  variant?: "task-checkpoint";
  heading?: {
    title: string;
    context?: ReactNode;
    actions?: ReactNode;
  };
  headingRef?: Ref<HTMLElement>;
  columns?: { single?: boolean; empty?: string };
  columnsRef?: Ref<HTMLDivElement>;
}) {
  return (
    <article
      {...props}
      className={cx(css.sheet, className)}
      data-detail-role={variant}
      data-compact-detail={compact || undefined}
    >
      {heading && (
        <header className={css.header} ref={headingRef}>
          <div>
            {variant && heading.context && <p>{heading.context}</p>}
            <h2 tabIndex={variant ? -1 : undefined}>{heading.title}</h2>
            {!variant && heading.context && <p>{heading.context}</p>}
          </div>
          <div className={css.actions}>{heading.actions}</div>
        </header>
      )}
      {columns ? (
        <div
          className={css.columns}
          ref={columnsRef}
          data-single-column={columns.single || undefined}
        >
          {columns.empty ? (
            <p className={css.empty}>{columns.empty}</p>
          ) : (
            children
          )}
        </div>
      ) : (
        children
      )}
    </article>
  );
}

export function DetailAction({
  className,
  ...props
}: ComponentProps<typeof Button>) {
  return <Button {...props} className={cx(css.headerAction, className)} />;
}

export function DetailChapterAction({
  className,
  ...props
}: ComponentProps<typeof IconButton>) {
  return <IconButton {...props} className={cx(css.headerAction, className)} />;
}

function DetailActor({
  actor,
  title,
  agent,
}: {
  actor: RoadActor;
  title: string;
  agent?: boolean;
}) {
  const { name, harness, tint } = actor;
  const named = title === name || title.startsWith(name + " ");
  return (
    <>
      {harness || tint ? (
        <span className={css.rowLead} aria-hidden="true">
          <CanvasActorTile actor={actor} size={20} />
        </span>
      ) : name && !agent ? (
        <span className={css.rowLead} role="img" aria-label={name} title={name}>
          <RecordMark actor={actor} size="sm" />
        </span>
      ) : null}
      <span className={css.rowText}>
        {(harness || (agent && name)) && !named && (
          <small className={css.actorName}>
            <bdi>{name}</bdi> <RecordHarness actor={actor} />
          </small>
        )}
        <strong>
          {harness && named ? (
            <>
              <span className={css.actorName}>
                {name} <RecordHarness actor={actor} />
              </span>
              {title.slice(name.length)}
            </>
          ) : (
            title
          )}
        </strong>
      </span>
    </>
  );
}

export function DetailEventLabel({
  actor,
  title,
  date,
  agent,
}: {
  actor: RoadActor;
  title: string;
  date: string;
  agent?: boolean;
}) {
  return (
    <>
      <DetailActor actor={actor} title={title} agent={agent} />
      <time className={css.rowEnd}>{date}</time>
    </>
  );
}

export function DetailEvent({
  actor,
  title,
  date,
  agent,
  excerpt,
  open,
  onOpenChange,
}: {
  actor: RoadActor;
  title: string;
  date: string;
  agent?: boolean;
  excerpt?: string;
  open?: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const label = (
    <DetailEventLabel actor={actor} title={title} date={date} agent={agent} />
  );
  if (!excerpt) return <div className={css.eventLine}>{label}</div>;
  return (
    <details className={css.event} open={open}>
      <summary
        onClick={(event) => {
          event.preventDefault();
          if (!event.currentTarget.closest("[inert]")) onOpenChange(!open);
        }}
      >
        {label}
      </summary>
      <p>{excerpt}</p>
    </details>
  );
}

export function DetailRequestRow({
  actor,
  title,
  label,
  taskRecord,
  onClick,
}: {
  actor: RoadActor;
  title: string;
  label: string;
  taskRecord?: { meta?: string; date?: string };
  onClick: () => void;
}) {
  return (
    <button
      className={css.record}
      type="button"
      aria-label={taskRecord ? undefined : label}
      data-task-record={taskRecord ? "" : undefined}
      onClick={onClick}
    >
      {taskRecord ? (
        <span className={css.rowText}>
          <strong>{title}</strong>
          <small className={css.taskRecordByline}>
            <span className={css.taskRecordActor}>
              <RecordMark actor={actor} size="xs" />
              <span>
                {actor.name} <RecordHarness actor={actor} />
              </span>
            </span>
            {taskRecord.meta && <span>{taskRecord.meta}</span>}
          </small>
        </span>
      ) : (
        <DetailActor actor={actor} title={title} />
      )}
      {taskRecord?.date ? (
        <time className={css.rowEnd}>{taskRecord.date}</time>
      ) : (
        <Icon icon={ChevronRight} className={css.rowEnd} />
      )}
    </button>
  );
}

export function DetailRecordRow({
  record,
  onClick,
}: {
  record: Thing;
  onClick: () => void;
}) {
  const file = record.files?.[0];
  const check = record.kind === "checked";
  const state =
    record.state === "review" || record.state === "shipped"
      ? "unchecked"
      : record.state;
  return (
    <button className={css.record} type="button" onClick={onClick}>
      {(check || record.kind === "made") && (
        <span className={css.rowLead}>
          {check ? (
            <Pip state={state ?? "unchecked"} size={20} />
          ) : file ? (
            <FileThumbnail
              preview={file.preview}
              size="xs"
              className={css.cover}
            />
          ) : (
            <StationGlyph kind="document" />
          )}
        </span>
      )}
      <span className={css.rowText}>
        <strong>{record.title}</strong>
        {record.line && <small>{record.line}</small>}
      </span>
      <Icon icon={ChevronRight} className={css.rowEnd} />
    </button>
  );
}

export function DetailRecordLink({
  href,
  title,
  onClick,
}: Pick<ComponentProps<typeof Link>, "href" | "onClick"> & { title: string }) {
  return (
    <Link className={css.record} href={href} onClick={onClick}>
      <strong className={css.rowText}>{title}</strong>
      <Icon icon={ChevronRight} className={css.rowEnd} />
    </Link>
  );
}
