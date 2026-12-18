import { Button } from "@lorebay/ui/button";
import { useState } from "react";
import { Who } from "./frame";
import { PriorVerdict } from "./prior-verdict";
import { Row, Says, WhenAppeared } from "./tabs";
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

export function DetailsTab({ view }: { view: TaskView }) {
  const [open, setOpen] = useState<string | null>(null);
  const { voidedVerdict } = view;
  const returns = voidedVerdict
    ? view.earlierVerdicts.filter(
        (record) => !matchesVoided(record, voidedVerdict),
      )
    : view.earlierVerdicts;
  const [latestReturn] = returns;
  const latestRecord = voidedVerdict ?? latestReturn;
  const sameVersionHistory =
    latestRecord?.version === view.version && !!latestRecord.id;
  const { details } = view;
  const reviewerQuestion = view.reading?.first.notes.find(
    ({ label }) => label === `${view.scene.agent} asks you:`,
  )?.words;
  const noteCount =
    Number(Boolean(reviewerQuestion)) + (details?.notes.length ?? 0);
  const recorded = details
    ? [
        {
          id: "next",
          name: "Next step",
          meta: details.next ? <q>{details.next}</q> : "None stated",
          body: details.next && (
            <Says words={details.next} about="" agent={view.scene.agent} />
          ),
        },
        {
          id: "decisions",
          name: "Decisions",
          meta: details.decisions.length ? (
            <span className={css.detailCount}>{details.decisions.length}</span>
          ) : (
            "None stated"
          ),
          body: details.decisions.length ? (
            <ul>
              {details.decisions.map((words, index) => (
                <li key={words}>
                  <Says words={words} about="" agent={view.scene.agent} />
                  <WhenAppeared view={view} id={`decision-${String(index)}`} />
                </li>
              ))}
            </ul>
          ) : null,
        },
        {
          id: "dead-end",
          name: "Didn’t work",
          meta: details.deadEnds.length ? (
            <span className={css.detailCount}>{details.deadEnds.length}</span>
          ) : (
            "None stated"
          ),
          body:
            details.deadEnds.length > 0 &&
            details.deadEnds.map((entry, index) => (
              <Says
                key={`${String(index)}-${entry}`}
                words={entry}
                about=""
                agent={view.scene.agent}
              />
            )),
        },
        {
          id: "notes",
          name: "Reviewer notes",
          meta: noteCount
            ? `${String(noteCount)} in the handoff`
            : "None stated",
          body: noteCount ? (
            <>
              {reviewerQuestion && (
                <>
                  <Says
                    words={reviewerQuestion}
                    about=" asks you"
                    agent={view.scene.agent}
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
                />
              ))}
            </>
          ) : null,
        },
      ]
    : [];
  const items = [
    ...recorded,
    ...(latestRecord &&
    (view.version > 1 || voidedVerdict || sameVersionHistory)
      ? [
          {
            id: "earlier",
            name: "Earlier verdicts",
            meta: (
              <Who
                name={latestRecord.who}
                words={`Version ${String(latestRecord.version)}${voidedVerdict ? " taken back" : sameVersionHistory ? "" : " returned"}`}
              />
            ),
            body: (
              <>
                {voidedVerdict && <PriorVerdict record={voidedVerdict} />}
                {returns.map((entry) => (
                  <PriorVerdict
                    key={entry.id ?? entry.version}
                    record={entry}
                    onNotMe={
                      view.canTakeBackVerdict &&
                      entry.version === view.version &&
                      entry.channel === view.scene.verdictChannel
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
                          When did this appear?
                        </Button>
                      )}
                  </PriorVerdict>
                ))}
              </>
            ),
          },
        ]
      : []),
  ];
  return (
    <>
      {items.length > 0 && (
        <ul className={css.list}>
          {items.map(({ id, name, meta, body }) => (
            <Row
              key={id}
              name={name}
              meta={id === "next" && open === id ? undefined : meta}
              open={open === id}
              onOpen={() => {
                setOpen(open === id ? null : id);
              }}
            >
              {body || "None stated"}
            </Row>
          ))}
        </ul>
      )}
      <ResultRecord view={view} />
    </>
  );
}
