"use client";

import { isolateText } from "../task-live-view/model";
import { outlineWords } from "../outline-words";
import { useFormats, type Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { useTranslations } from "#translator";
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
import { DialogDone } from "../../../../shell/dialog-parts";
import {
  followRouteLink,
  isPlainLinkClick,
} from "../../../../shell/route-navigation";
import { PersonLine } from "./request-panel";
import type { Scene } from "./records";
import type { GoalLiveViewProps, Open } from "./view-model";
import css from "./catch-up.module.css";

type CatchUpData = NonNullable<GoalLiveViewProps["catchUp"]>;

function chapterFacts(
  t: Translate,
  formats: Formats,
  facts: CatchUpData["chapterDigests"][number]["facts"],
) {
  const results = t("web.goalOutlines.chapter.results");
  const spend = t("web.goalOutlines.history.spend");
  if (facts.kind === "standing")
    return [
      [results, formats.number(facts.results)],
      ...(facts.missing === undefined
        ? []
        : [
            [
              t("web.goalOutlines.catchUp.updateHeading"),
              t("web.goalOutlines.catchUp.missingUpdate", {
                reason: facts.missing,
              }),
            ],
          ]),
      ...(facts.plan > 0
        ? [
            [
              t("web.goalOutlines.catchUp.planRevisions"),
              formats.number(facts.plan),
            ],
          ]
        : []),
      [spend, facts.spend ?? t("web.goalOutlines.history.spendMissing")],
    ];

  return [
    [
      t("web.goalOutlines.catchUp.checks"),
      t("web.goalOutlines.catchUp.checkFlips", { count: facts.checks }),
    ],
    [
      t("web.goalOutlines.plan.title"),
      t("web.goalOutlines.catchUp.revisions", { count: facts.plan }),
    ],
    ...(facts.ended > 0 || facts.failed > 0
      ? [
          [
            t("web.goalOutlines.work.tasks"),
            facts.ended > 0 && facts.failed > 0
              ? t("web.goalOutlines.catchUp.endedFailed", {
                  ended: facts.ended,
                  failed: facts.failed,
                })
              : facts.ended > 0
                ? t("web.goalOutlines.catchUp.endedOnly", {
                    ended: facts.ended,
                  })
                : t("web.goalOutlines.catchUp.failedOnly", {
                    failed: facts.failed,
                  }),
          ],
        ]
      : []),
    [
      results,
      t("web.goalOutlines.catchUp.deliveredReturned", {
        delivered: facts.results,
        returned: facts.returned,
      }),
    ],
    [
      t("web.goalOutlines.catchUp.questions"),
      t("web.goalOutlines.catchUp.answeredCount", { count: facts.answered }),
    ],
    [
      spend,
      t("web.goalOutlines.catchUp.spendCrossings", {
        spend: facts.spend ?? t("web.goalOutlines.catchUp.noSpend"),
        count: facts.budgetCrossings,
      }),
    ],
  ];
}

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
  const t = useTranslations();
  const formats = useFormats();
  const {
    lastSeenAt,
    latestUpdate,
    chapterDigests,
    exceptions,
    onMarkAllSeen,
  } = data;
  const healthHref = latestUpdate?.healthHref;
  const counts = lastSeenAt.counts;
  const countSummary = t("web.goalOutlines.catchUp.summary", {
    ...counts,
    checks: counts.checks ?? 0,
    showChecks: counts.checks === undefined ? "no" : "yes",
    failed: counts.failed ?? 0,
    failures: counts.failures ?? 0,
    failureStyle:
      counts.failed !== undefined
        ? "failed"
        : counts.failures !== undefined
          ? "failures"
          : "none",
    answered: counts.answered ?? 0,
    decisions: counts.decisions ?? 0,
    requests: counts.requests ?? 0,
    missedWeek: counts.missedWeek ?? 0,
  });
  const steps = [
    ...scene.asks
      .filter(({ waitsOnId }) => waitsOnId === scene.readerId)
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
    ...exceptions.map(({ id, text, kind, week }) => ({
      kind: "exception" as const,
      key: `exception:${id}`,
      text,
      reason: kind,
      week,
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
      {outlineWords.previous(t)}
    </Button>
  );
  const next = (
    <Button
      variant="primary"
      data-testid="catch-up-next"
      size="page-action"
      onClick={() => {
        if (position < steps.length - 1) turn(1);
        else setExpanded(false);
      }}
    >
      {position < steps.length - 1
        ? outlineWords.next(t)
        : outlineWords.liveDone(t)}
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
      <section
        className={css.summary}
        aria-label={outlineWords.sinceYouLooked(t)}
      >
        <p ref={summary} tabIndex={-1}>
          {t.rich("web.goalOutlines.catchUp.sinceSummary", {
            heading: () => <strong>{outlineWords.sinceYouLooked(t)}</strong>,
            age: () => (
              <time dateTime={lastSeenAt.dateTime}>
                {formats.ago(lastSeenAt.ageMinutes)}
              </time>
            ),
            counts: () => (
              <span role="status">
                {lastSeenAt.allSeen
                  ? t("web.goalOutlines.catchUp.allSeen")
                  : countSummary}
              </span>
            ),
          })}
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
                {outlineWords.markAllSeen(t)}
              </Button>
            )}
            <DialogTrigger
              render={
                <Button
                  ref={trigger}
                  data-testid="catch-up-start"
                  variant="secondary"
                  size="page-action"
                  trailingIcon={ChevronRight}
                />
              }
            >
              {outlineWords.stepThrough(t)}
            </DialogTrigger>
          </div>
        )}
      </section>
      <DialogBackdrop />
      <DialogContent layout="divided" data-testid="catch-up-tour">
        <DialogHeader>
          <DialogTitle aria-live="polite">
            {!latestUpdate || noSteps
              ? outlineWords.sinceYouLooked(t)
              : t("web.goalOutlines.catchUp.progress", {
                  current: position + 1,
                  total: steps.length,
                })}
          </DialogTitle>
          <DialogClose aria-label={t("web.goalOutlines.catchUp.close")} />
        </DialogHeader>
        <DialogBody ref={body} className={css.body}>
          {!latestUpdate ? (
            <>
              <p>
                <strong>
                  {t("web.goalOutlines.catchUp.noUpdate", {
                    date: formats.monthDay(lastSeenAt.dateTime),
                  })}
                </strong>
              </p>
              <p>{countSummary}</p>
            </>
          ) : (
            <>
              {step?.kind === "request" && (
                <>
                  <h2>{outlineWords.waitingOnYou(t)}</h2>
                  <p>{step.request.title}</p>
                  <Button
                    variant="secondary"
                    size="page-action"
                    onClick={() => {
                      go({ kind: "request", id: step.request.id });
                    }}
                  >
                    {outlineWords.openRequest(t)}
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
                            {t("web.goalOutlines.catchUp.update")}
                          </PersonLine>
                        </>
                      ) : step.chapter.live ? (
                        t("web.goalOutlines.catchUp.currentChapter")
                      ) : null)}
                  </p>
                  <dl className={css.facts}>
                    {chapterFacts(t, formats, step.facts).map(
                      ([name, value]) => (
                        <div key={name}>
                          <dt>{name}</dt>
                          <dd>{value}</dd>
                        </div>
                      ),
                    )}
                  </dl>
                  <Button
                    variant="secondary"
                    size="page-action"
                    onClick={() => {
                      go({ kind: "chapter", id: step.chapter.id });
                    }}
                  >
                    {t("web.goalOutlines.catchUp.openChapter")}
                  </Button>
                </>
              )}
              {step?.kind === "exception" && (
                <>
                  <h2>{t("web.goalOutlines.catchUp.exception")}</h2>
                  <p dir="auto">
                    {t("web.goalOutlines.catchUp.exceptionDetail", {
                      kind: step.reason,
                      text: isolateText(step.text),
                      week: step.week ?? 0,
                    })}
                  </p>
                </>
              )}
              <p>
                {!atLatest && (
                  <>
                    <q>{latestUpdate.headline}</q>
                    {" · "}
                  </>
                )}
                <PersonLine
                  name={latestUpdate.author}
                  words={(person) =>
                    t.rich("web.goalOutlines.catchUp.reported", {
                      person: () => person,
                      health: (text) => <bdi>{text}</bdi>,
                      healthText: t("web.goalOutlines.catchUp.healthStatus", {
                        state: latestUpdate.statedHealth,
                      }),
                    })
                  }
                />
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
                      {t("web.goalOutlines.catchUp.health")}
                    </Link>
                  </>
                )}
              </p>
            </>
          )}
        </DialogBody>
        {latestUpdate && !noSteps ? (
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
        ) : (
          phone && (
            <DialogFooter>
              <DialogDone />
            </DialogFooter>
          )
        )}
      </DialogContent>
    </Dialog>
  );
}
