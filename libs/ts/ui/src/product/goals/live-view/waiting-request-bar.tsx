"use client";

import { useTranslations } from "#translator";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { CanvasActorTile, RecordMark, type RoadActor } from "./record-mark";
import css from "./waiting-request-bar.module.css";

export interface WaitingRequestBarProps {
  actor: RoadActor;
  title: string;
  amount?: string;
  action: string;
  position: number;
  total: number;
  phone: boolean;
  disabled?: boolean;
  layout?: "canvas" | "outline";
  enlargedText?: boolean;
  neutral?: boolean;
  taskRequest?: { state: "waiting" | "other" | "held"; detail?: string };
  onPrevious: () => void;
  onNext: () => void;
  onOpen: () => void;
}

export function WaitingRequestBar({
  actor,
  title,
  amount,
  action,
  position,
  total,
  phone,
  disabled,
  layout,
  enlargedText,
  neutral,
  taskRequest,
  onPrevious,
  onNext,
  onOpen,
}: WaitingRequestBarProps) {
  const t = useTranslations();
  const quiet = taskRequest?.state === "other";
  const held = taskRequest?.state === "held";
  const figure = amount && <span className={css.amount}>{amount}</span>;
  const pager = total > 1 && (
    <div
      className={css.pager}
      aria-label={t("ui.goalLive.requestBar.waitingOnYou")}
    >
      <IconButton
        size={taskRequest ? "page-action" : "touch"}
        variant="ghost"
        icon={ChevronLeft}
        label={t("ui.goalLive.requestBar.previous")}
        onClick={onPrevious}
      />
      <span>{t("ui.goalLive.requestBar.position", { position, total })}</span>
      <IconButton
        size={taskRequest ? "page-action" : "touch"}
        variant="ghost"
        icon={ChevronRight}
        label={t("ui.goalLive.requestBar.next")}
        onClick={onNext}
      />
    </div>
  );
  return (
    <aside
      className={css.request}
      data-story-box=""
      data-story-request=""
      data-phone={phone || undefined}
      data-task-request={taskRequest?.state}
      data-layout={layout}
      data-large-text={enlargedText || undefined}
      data-with-panel={(neutral && !phone) || undefined}
    >
      {quiet ? (
        <span className={css.otherAnswerer}>
          {actor.name && <RecordMark actor={actor} />}
          <span data-request-words="">{title}</span>
        </span>
      ) : (
        !held &&
        actor.name &&
        (taskRequest && !actor.harness && !actor.tint ? (
          <span role="img" aria-label={actor.name}>
            <RecordMark actor={actor} />
          </span>
        ) : (
          <CanvasActorTile
            actor={actor}
            size={taskRequest ? 24 : 28}
            announce
          />
        ))
      )}
      <div className={css.requestCopy}>
        {!quiet && <strong data-request-words="">{title}</strong>}
        {(phone || quiet) && taskRequest?.detail && (
          <span>{taskRequest.detail}</span>
        )}
        {!phone && figure}
      </div>
      {phone && (figure || pager) && (
        <div className={css.phoneRequestMeta}>
          {figure}
          {pager}
        </div>
      )}
      {!phone && taskRequest && pager}
      <Button
        className={css.action}
        size="page-action"
        density={taskRequest ? "compact" : undefined}
        variant={quiet ? "ghost" : neutral || held ? "secondary" : "primary"}
        trailingIcon={quiet ? ChevronRight : undefined}
        disabled={disabled}
        onClick={onOpen}
        data-live-request-action=""
      >
        {action}
      </Button>
      {!phone && !taskRequest && pager}
    </aside>
  );
}
