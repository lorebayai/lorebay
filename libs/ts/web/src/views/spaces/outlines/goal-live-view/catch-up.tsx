"use client";

import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@lorebay/ui/dialog";
import { Link } from "@lorebay/ui/link";
import { ChevronRight } from "lucide-react";
import { useRef, useState } from "react";
import {
  followRouteLink,
  isPlainLinkClick,
} from "../../../../shell/route-navigation";
import { PersonLine } from "./request-panel";
import type { Scene } from "./records";
import type { GoalLiveViewProps, Open } from "./view-model";
import css from "./catch-up.module.css";

type CatchUpData = NonNullable<GoalLiveViewProps["catchUp"]>;

export function CatchUp({
  data,
  scene,
  phone,
  openRecord,
  onNavigate,
}: {
  data: CatchUpData;
  scene: Scene;
  phone: boolean;
  openRecord: (target: Open, origin?: HTMLElement) => void;
  onNavigate: (href: string) => void;
}) {
  const {
    lastSeenAt,
    latestUpdate,
    chapterDigests,
    exceptions,
    onMarkAllSeen,
  } = data;
  const healthHref = latestUpdate?.healthHref;
  const steps = [
    ...scene.asks
      .filter(({ waitsOn }) => waitsOn === scene.reader)
      .map((request) => ({
        kind: "request" as const,
        key: `request:${request.id}`,
        request,
      })),
    ...chapterDigests.flatMap(({ id, facts }) => {
      const chapter = scene.chapters.find((chapter) => chapter.id === id);
      return chapter
        ? [{ kind: "chapter" as const, key: `chapter:${id}`, chapter, facts }]
        : [];
    }),
    ...exceptions.map(({ id, text }) => ({
      kind: "exception" as const,
      key: `exception:${id}`,
      text,
    })),
  ];
  const [expanded, setExpanded] = useState(false);
  const [stepKey, setStepKey] = useState<string>();
  const trigger = useRef<HTMLButtonElement>(null);
  const summary = useRef<HTMLParagraphElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const position = Math.max(
    0,
    steps.findIndex(({ key }) => key === stepKey),
  );
  const step = steps[position];
  const atLatest =
    step?.kind === "chapter" && step.chapter.id === latestUpdate?.chapterId;
  const noSteps = !step;

  function turn(offset: number) {
    setStepKey(steps[position + offset]?.key);
    if (body.current) body.current.scrollTop = 0;
  }

  const previous = (
    <Button
      variant="ghost"
      size="page-action"
      disabled={position === 0}
      onClick={() => {
        turn(-1);
      }}
    >
      Previous
    </Button>
  );
  const next = (
    <Button
      variant="primary"
      size="page-action"
      onClick={() => {
        if (position < steps.length - 1) turn(1);
        else setExpanded(false);
      }}
    >
      {position < steps.length - 1 ? "Next" : "Done"}
    </Button>
  );

  function go(target: Open) {
    setExpanded(false);
    openRecord(target, trigger.current ?? undefined);
  }

  return (
    <Dialog
      open={expanded && !lastSeenAt.allSeen}
      onOpenChange={(value) => {
        if (value) setStepKey(undefined);
        setExpanded(value);
      }}
      presentation={phone ? "sheet" : "auto"}
    >
      <section className={css.summary} aria-label="Since you looked">
        <p ref={summary} tabIndex={-1}>
          <strong>Since you looked</strong>{" "}
          <time dateTime={lastSeenAt.dateTime}>{lastSeenAt.age}</time>
          {" · "}
          <span role="status">
            {lastSeenAt.allSeen ? "All seen" : lastSeenAt.counts}
          </span>
        </p>
        {!lastSeenAt.allSeen && (
          <div className={css.actions}>
            {onMarkAllSeen && (
              <Button
                variant="ghost"
                size="page-action"
                onClick={() => {
                  summary.current?.focus({ preventScroll: true });
                  onMarkAllSeen();
                }}
              >
                Mark all seen
              </Button>
            )}
            <DialogTrigger
              render={
                <Button
                  ref={trigger}
                  variant="secondary"
                  size="page-action"
                  trailingIcon={ChevronRight}
                />
              }
            >
              Step through
            </DialogTrigger>
          </div>
        )}
      </section>
      <DialogBackdrop />
      <DialogContent layout="divided">
        <DialogHeader>
          <DialogTitle aria-live="polite">
            {!latestUpdate || noSteps
              ? "Since you looked"
              : `Catching up · ${String(position + 1)} of ${String(steps.length)}`}
          </DialogTitle>
          <DialogClose aria-label="Close catch-up" />
        </DialogHeader>
        <DialogBody ref={body} className={css.body}>
          {!latestUpdate ? (
            <>
              <p>
                <strong>No goal update since {lastSeenAt.label}</strong>
              </p>
              <p>{lastSeenAt.counts}</p>
            </>
          ) : (
            <>
              {step?.kind === "request" && (
                <>
                  <h2>Waiting on you</h2>
                  <p>{step.request.title}</p>
                  <Button
                    variant="secondary"
                    size="page-action"
                    onClick={() => {
                      go({ kind: "request", id: step.request.id });
                    }}
                  >
                    Open request
                  </Button>
                </>
              )}
              {step?.kind === "chapter" && (
                <>
                  <h2>
                    {atLatest ? (
                      <q>{latestUpdate.headline}</q>
                    ) : (
                      step.chapter.name
                    )}
                  </h2>
                  <p>
                    {step.chapter.dates}
                    {!atLatest &&
                      (step.chapter.by ? (
                        <>
                          {" · "}
                          <PersonLine name={step.chapter.by}>
                            {" "}
                            · Update
                          </PersonLine>
                        </>
                      ) : step.chapter.live ? (
                        " · Current chapter"
                      ) : null)}
                  </p>
                  <dl className={css.facts}>
                    {step.facts.map(({ name, value }) => (
                      <div key={name}>
                        <dt>{name}</dt>
                        <dd>{value}</dd>
                      </div>
                    ))}
                  </dl>
                  <Button
                    variant="secondary"
                    size="page-action"
                    onClick={() => {
                      go({ kind: "chapter", id: step.chapter.id });
                    }}
                  >
                    Open chapter
                  </Button>
                </>
              )}
              {step?.kind === "exception" && (
                <>
                  <h2>Exception</h2>
                  <p dir="auto">{step.text}</p>
                </>
              )}
              <p>
                {!atLatest && (
                  <>
                    <q>{latestUpdate.headline}</q>
                    {" · "}
                  </>
                )}
                <PersonLine name={latestUpdate.author}>
                  {" "}
                  reported {latestUpdate.statedHealth}.
                </PersonLine>
                {healthHref && (
                  <>
                    {" "}
                    <Link
                      href={healthHref}
                      onClick={(event) => {
                        if (isPlainLinkClick(event)) setExpanded(false);
                        followRouteLink(event, healthHref, onNavigate);
                      }}
                    >
                      See goal health
                    </Link>
                  </>
                )}
              </p>
            </>
          )}
        </DialogBody>
        {latestUpdate && !noSteps && (
          <DialogFooter>
            <div className={css.navigation} data-phone={phone || undefined}>
              {phone ? (
                <>
                  {next}
                  {previous}
                </>
              ) : (
                <>
                  {previous}
                  {next}
                </>
              )}
            </div>
          </DialogFooter>
        )}
      </DialogContent>
    </Dialog>
  );
}
