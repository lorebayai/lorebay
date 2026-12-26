import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { Button } from "@lorebay/ui/button";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { useState } from "react";
import { Who } from "./frame";
import { PriorVerdict } from "./prior-verdict";
import { Row, Says, StaticRow, WhenAppeared } from "./tabs";
import { ResultRecord } from "./task-record";
import type { EarlierVerdict, TaskView, VoidedVerdict } from "./use-task";
import css from "./tabs.module.css";

function matchesVoided(record: EarlierVerdict, voided: VoidedVerdict) {
  return record.id && voided.id
    ? record.id === voided.id
    : record.version === voided.version &&
        record.who === voided.who &&
        record.channel === voided.channel &&
        record.words === voided.words;
}

function orderedUniqueVerdicts(
  verdicts: readonly EarlierVerdict[],
  selectedVersion: number,
  voidedVerdict?: VoidedVerdict,
): EarlierVerdict[] {
  const seen = new Set<string>();
  const filtered: EarlierVerdict[] = [];
  for (const entry of verdicts) {
    if (voidedVerdict && matchesVoided(entry, voidedVerdict)) continue;
    if (selectedVersion > 0 && entry.version > selectedVersion) continue;
    const dedupeKey =
      entry.id ??
      `${String(entry.version)}:${String(entry.sequence ?? "")}:${entry.who}:${entry.words}`;
    if (seen.has(dedupeKey)) continue;
    seen.add(dedupeKey);
    filtered.push(entry);
  }
  return filtered.sort((a, b) => {
    if (b.version !== a.version) return b.version - a.version;
    return (b.sequence ?? 0) - (a.sequence ?? 0);
  });
}

function EarlierVerdictsStatus({
  resultsPage,
  buttonSize,
}: {
  resultsPage: NonNullable<TaskView["resultsPage"]>;
  buttonSize: TaskView["buttonSize"];
}) {
  const t = useTranslations();
  return (
    <>
      {resultsPage.error && !resultsPage.loading && (
        <OutcomeLine
          outcome={{ kind: "failed", message: resultsPage.error }}
          onRetry={resultsPage.onRetry}
        />
      )}
      {resultsPage.loading && !resultsPage.hasMore && (
        <p role="status" className={css.outcomeMeta}>
          {t("web.tasks.taskReview.loadingEarlierVerdicts")}
        </p>
      )}
      {resultsPage.hasMore && (
        <div className={css.moreVerdicts}>
          <Button
            variant="ghost"
            size={buttonSize}
            loading={resultsPage.loading}
            loadingLabel={t("web.tasks.taskPage.loadingEllipsis")}
            onClick={resultsPage.onMore}
          >
            {t("web.tasks.taskReview.showEarlierVerdicts")}
          </Button>
        </div>
      )}
    </>
  );
}

export function DetailsTab({ view }: { view: TaskView }) {
  const t = useTranslations();
  const format = useFormats();
  const { voidedVerdict, resultsPage } = view;
  const returns = orderedUniqueVerdicts(
    view.earlierVerdicts,
    view.version,
    voidedVerdict,
  );
  const matchingNotMe = Boolean(
    view.canTakeBackVerdict &&
    view.takeBackVerdictId &&
    returns.some(
      (entry) => !entry.voidedBy && entry.id === view.takeBackVerdictId,
    ),
  );
  const [open, setOpen] = useState<string | null>(
    matchingNotMe ? "earlier" : null,
  );
  const [openedForNotMe, setOpenedForNotMe] = useState<string | undefined>(
    matchingNotMe ? view.takeBackVerdictId : undefined,
  );
  if (matchingNotMe && openedForNotMe !== view.takeBackVerdictId) {
    setOpenedForNotMe(view.takeBackVerdictId);
    setOpen("earlier");
  }
  const [latestReturn] = returns;
  const latestRecord = voidedVerdict ?? latestReturn;
  const sameVersionHistory =
    latestRecord?.version === view.version && Boolean(latestRecord.id);
  const showEarlier =
    Boolean(latestRecord) &&
    (view.version > 1 ||
      view.version === 0 ||
      Boolean(voidedVerdict) ||
      sameVersionHistory);
  const { details } = view;
  const reviewerQuestion = view.reading?.places
    .flatMap(({ notes }) => notes)
    .find(
      (note) =>
        Boolean(note.reviewLine) ||
        note.label === `${view.scene.agent} asks you:`,
    )?.words;
  const noteCount =
    Number(Boolean(reviewerQuestion)) + (details?.notes.length ?? 0);
  const recorded = details
    ? [
        {
          id: "next",
          name: t("web.tasks.taskPage.nextStepLabel"),
          meta: t("web.tasks.taskPage.statedMeta"),
          body: details.next && (
            <Says
              words={details.next}
              about=""
              agent={view.scene.agent}
              harness={view.scene.harness}
            />
          ),
        },
        {
          id: "decisions",
          name: t("web.tasks.taskPage.sectionDecisions"),
          meta: format.number(details.decisions.length),
          body: details.decisions.length ? (
            <ul>
              {details.decisions.map((words, index) => (
                <li key={words}>
                  <Says
                    words={words}
                    about=""
                    agent={view.scene.agent}
                    harness={view.scene.harness}
                  />
                  <WhenAppeared view={view} id={`decision-${String(index)}`} />
                </li>
              ))}
            </ul>
          ) : null,
        },
        {
          id: "dead-end",
          name: t("web.tasks.taskPage.didntWorkLabel"),
          meta: format.number(details.deadEnds.length),
          body:
            details.deadEnds.length > 0 &&
            details.deadEnds.map((entry, index) => (
              <Says
                key={`${String(index)}-${entry}`}
                words={entry}
                about=""
                agent={view.scene.agent}
                harness={view.scene.harness}
              />
            )),
        },
        {
          id: "notes",
          name: t("web.tasks.taskPage.reviewerNotesLabel"),
          meta: format.number(noteCount),
          body: noteCount ? (
            <>
              {reviewerQuestion && (
                <>
                  <Says
                    words={reviewerQuestion}
                    about={t("web.tasks.taskPage.asksYouSuffix")}
                    agent={view.scene.agent}
                    harness={view.scene.harness}
                  />
                  <WhenAppeared view={view} id="question" />
                </>
              )}
              {details.notes.map((entry, index) => (
                <Says
                  key={`${String(index)}-${entry}`}
                  words={entry}
                  about=""
                  agent={view.scene.agent}
                  harness={view.scene.harness}
                />
              ))}
            </>
          ) : null,
        },
      ].filter(({ body }) => Boolean(body))
    : [];
  const hasEarlier = Boolean(showEarlier && latestRecord);
  const hasHistoryControls = Boolean(
    resultsPage &&
    ((resultsPage.error && !resultsPage.loading) ||
      resultsPage.loading ||
      resultsPage.hasMore),
  );
  const latestReviewState =
    voidedVerdict || latestRecord?.voidedBy
      ? "voided"
      : latestRecord?.review === "accepted" ||
          latestRecord?.review === "changes_requested" ||
          latestRecord?.review === "declined"
        ? latestRecord.review
        : "none";
  const items = [
    ...recorded,
    ...(hasEarlier && latestRecord
      ? [
          {
            id: "earlier",
            name: t("web.tasks.taskReview.earlierVerdicts"),
            meta: (
              <Who
                name={latestRecord.who}
                words={t("web.tasks.taskReview.latestVerdictSummary", {
                  version: latestRecord.version,
                  state: latestReviewState,
                })}
              />
            ),
            body: (
              <>
                {voidedVerdict && <PriorVerdict record={voidedVerdict} />}
                {returns.map((entry) => (
                  <PriorVerdict
                    key={entry.id ?? entry.version}
                    record={entry}
                    buttonSize={view.buttonSize}
                    onNotMe={
                      view.canTakeBackVerdict &&
                      !entry.voidedBy &&
                      entry.id !== undefined &&
                      entry.id === view.takeBackVerdictId
                        ? view.takeBackVerdict
                        : undefined
                    }
                  >
                    {entry.version === 1 &&
                      view.historyLocations?.verdict !== undefined && (
                        <Button
                          variant="ghost"
                          size={view.buttonSize}
                          onClick={() => {
                            view.whenAppeared("verdict");
                          }}
                        >
                          {t("web.tasks.taskPage.whenAppeared")}
                        </Button>
                      )}
                  </PriorVerdict>
                ))}
                {resultsPage && (
                  <EarlierVerdictsStatus
                    resultsPage={resultsPage}
                    buttonSize={view.buttonSize}
                  />
                )}
              </>
            ),
          },
        ]
      : []),
  ];
  const showStandaloneHistory = Boolean(
    resultsPage &&
    ((!hasEarlier && hasHistoryControls) ||
      (hasEarlier &&
        open !== "earlier" &&
        resultsPage.error &&
        !resultsPage.loading)),
  );
  return (
    <>
      {items.length > 0 && (
        <ul className={css.list}>
          {items.map(({ id, name, meta, body }) =>
            body ? (
              <Row
                key={id}
                name={name}
                meta={meta}
                open={open === id}
                onOpen={() => {
                  setOpen(open === id ? null : id);
                }}
              >
                {body}
              </Row>
            ) : (
              <StaticRow key={id} name={name} meta={meta} />
            ),
          )}
        </ul>
      )}
      {showStandaloneHistory && resultsPage && (
        <div className={css.moreVerdicts}>
          <EarlierVerdictsStatus
            resultsPage={resultsPage}
            buttonSize={view.buttonSize}
          />
        </div>
      )}
      <ResultRecord view={view} />
    </>
  );
}
