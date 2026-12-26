"use client";

import { useTranslations } from "#translator";
import { Button } from "../../../primitives/button";
import { Skeleton } from "../../../primitives/skeleton";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { useLayoutEffect, useRef, useState } from "react";
import { watchRoadSize } from "./live-road-camera";
import { RecordHarness, RecordMark, type RoadActor } from "./record-mark";
import css from "./live-stage-state.module.css";

export function LoadingLiveStage({
  phone,
  task,
}: {
  phone: boolean;
  task?: boolean;
}) {
  const t = useTranslations();
  const frame = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const node = frame.current;
    const parent = node?.parentElement;
    if (!node || !parent || phone) return;
    const measure = () => {
      const top = node.getBoundingClientRect().top;
      node.style.minBlockSize = `${String(Math.max(330, innerHeight - top - 39))}px`;
    };
    measure();
    return watchRoadSize([parent], measure);
  }, [phone, task]);
  if (task)
    return (
      <div
        className={css.loading}
        ref={frame}
        data-task-loading=""
        data-phone={phone || undefined}
        data-live-stage=""
        role="status"
        aria-busy="true"
      >
        <VisuallyHidden>
          {t("ui.goalLive.liveStage.loadingTask")}
        </VisuallyHidden>
        <div className={css.taskLoadingRoad} aria-hidden="true" />
        <div className={css.loadingNow} aria-hidden="true">
          <Skeleton />
          <Skeleton />
          <Skeleton />
        </div>
        <div className={css.taskLoadingFiles} aria-hidden="true">
          <Skeleton shape="block" />
          <Skeleton shape="block" />
          {!phone && <Skeleton shape="block" />}
        </div>
      </div>
    );
  return (
    <div
      className={css.loading}
      data-phone={phone || undefined}
      data-live-stage=""
      role="status"
      aria-busy="true"
    >
      <VisuallyHidden>{t("ui.goalLive.liveStage.loading")}</VisuallyHidden>
      <div className={css.loadingCanvas} aria-hidden="true">
        <svg
          className={css.loadingRoad}
          viewBox="0 0 1000 240"
          preserveAspectRatio="none"
          aria-hidden="true"
        >
          <path d="M0 127 C140 127 130 100 220 100 S420 129 500 129" />
          <path d="M500 129 C665 129 705 120 1000 120" strokeDasharray="12 9" />
        </svg>
        <svg
          className={css.loadingUpright}
          viewBox="0 0 48 480"
          preserveAspectRatio="none"
          aria-hidden="true"
        >
          <path d="M24 24 C24 110 20 144 24 210" />
          <path d="M24 210 V440" strokeDasharray="10 8" />
        </svg>
        <div className={css.loadingStation}>
          <Skeleton shape="circle" />
          <Skeleton />
          <Skeleton />
        </div>
        <div className={css.loadingNow}>
          <Skeleton className={css.loadingHeading} />
          <Skeleton />
          <Skeleton />
          <Skeleton />
        </div>
        <div className={css.loadingFinish}>
          <Skeleton shape="block" />
          <div>
            <Skeleton shape="circle" />
            <Skeleton shape="circle" />
            <Skeleton shape="circle" />
          </div>
        </div>
      </div>
      <div className={css.loadingStrip} aria-hidden="true">
        {[0, 1, 2, 3].map((pill) => (
          <Skeleton shape="block" key={pill} />
        ))}
      </div>
    </div>
  );
}

export function UnassignedNotice({
  phone,
  actor,
  prompt,
  onNavigate,
}: {
  phone: boolean;
  actor: RoadActor;
  prompt: {
    href: string;
    connected: boolean;
    words: string;
    connectHref?: string;
  };
  onNavigate: (href: string) => void;
}) {
  const t = useTranslations();
  const stage = useRef<HTMLElement>(null);
  const [copied, setCopied] = useState(false);
  const [showPrompt, setShowPrompt] = useState(false);
  useLayoutEffect(() => {
    const element = stage.current;
    if (!element || phone) return;
    const measure = () => {
      const top = element.getBoundingClientRect().top + window.scrollY;
      const textSize = parseFloat(
        getComputedStyle(document.documentElement).fontSize,
      );
      const height =
        textSize > 24 ? 835 : Math.max(376, Math.floor(innerHeight - top - 41));
      element.style.setProperty("--stage-height", `${String(height)}px`);
    };
    measure();
    const observer = new ResizeObserver(measure);
    const above =
      element.previousElementSibling ??
      element.parentElement?.previousElementSibling;
    if (above) observer.observe(above);
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [phone]);
  const address = prompt.href;
  const words = prompt.words;
  const copy = (text: string) => {
    if (!window.isSecureContext) {
      setShowPrompt(true);
      return;
    }
    // `navigator.clipboard` can be undefined, which throws before a promise exists.
    void Promise.resolve()
      .then(() => navigator.clipboard.writeText(text))
      .then(
        () => {
          setCopied(true);
        },
        () => {
          setShowPrompt(true);
        },
      );
  };
  return (
    <section
      ref={stage}
      className={css.unassigned}
      aria-label={t("ui.goalLive.liveStage.giveGoal")}
      data-live-stage=""
      data-phone={phone || undefined}
    >
      <div className={css.unassignedCard}>
        <span className={css.unassignedPerson}>
          <RecordMark actor={actor} /> {actor.name}{" "}
          <RecordHarness actor={actor} />
        </span>
        <h2>
          {t(
            prompt.connected
              ? "ui.goalLive.liveStage.giveGoal"
              : "ui.goalLive.liveStage.connectToTake",
          )}
        </h2>
        <p>
          {t(
            prompt.connected
              ? "ui.goalLive.liveStage.pastePrompt"
              : "ui.goalLive.liveStage.teammate",
          )}
        </p>
        {prompt.connected ? (
          <Button
            variant="primary"
            size={phone ? "touch" : "lg"}
            onClick={() => {
              copy(words);
            }}
          >
            {t("ui.goalLive.liveStage.copyPrompt")}
          </Button>
        ) : (
          <div className={css.unassignedActions}>
            <Button
              variant="primary"
              size={phone ? "touch" : "lg"}
              onClick={() => {
                if (prompt.connectHref) onNavigate(prompt.connectHref);
              }}
            >
              {t("ui.goalLive.liveStage.connectTool")}
            </Button>
            <Button
              variant="secondary"
              size={phone ? "touch" : "lg"}
              onClick={() => {
                copy(address);
              }}
            >
              {t("ui.goalLive.liveStage.copyForTeammate")}
            </Button>
          </div>
        )}
        {showPrompt && (
          <p className={css.copyFallback}>
            {prompt.connected ? words : address}
          </p>
        )}
        <VisuallyHidden role="status">
          {copied ? t("ui.goalLive.liveStage.copied") : ""}
        </VisuallyHidden>
      </div>
    </section>
  );
}
