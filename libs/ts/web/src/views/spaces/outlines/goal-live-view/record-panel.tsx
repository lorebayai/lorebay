"use client";

import { useFormats } from "@lorebay/ui/format";
import { outlineWords } from "../outline-words";
import { isolateText } from "../task-live-view/model";
import { useTranslations } from "#translator";
import { RecordList } from "@lorebay/ui/goal-live-road";
import { Button } from "@lorebay/ui/button";
import { Link } from "@lorebay/ui/link";
import { ReceiptRow } from "@lorebay/ui/receipt-row";
import { Pip } from "@lorebay/ui/goal-live-road";
import { Textarea } from "@lorebay/ui/textarea";
import { useId, useRef, useState } from "react";
import {
  allowedRouteHref,
  followRouteLink,
  isPlainLinkClick,
} from "../../../../shell/route-navigation";
import { FileRecords, PersonLine } from "./request-panel";
import { RecordRow as Row } from "@lorebay/ui/goal-live-road";
import { useActor } from "./actors";
import { openThing } from "./chapter-panel";
import {
  allThings,
  checkOf,
  findThing,
  type Check,
  type Step,
  type Thing,
} from "./records";
import css from "./panel-content.module.css";
import type { PanelSelection, LiveView, Suggestion } from "./view-model";

function suggestionError(text: string) {
  if (!text.trim()) return "empty";
  if (Array.from(text).length > 2_000) return "too-long";
}

export function CheckRows({
  view,
  open,
}: {
  view: LiveView;
  open: PanelSelection;
}) {
  return (
    <RecordList>
      {view.scene.checks.map((item) => (
        <Row
          key={item.id}
          title={item.name}
          line={item.words}
          mark={<Pip state={item.state} size={20} />}
          onClick={() => {
            open({ kind: "check", id: item.id });
          }}
        />
      ))}
    </RecordList>
  );
}

export type RelatedWorkItem =
  | { id: string; title: string; kind: "thing"; thing: Thing }
  | { id: string; title: string; kind: "step" };

export function relatedWork(
  view: LiveView,
  links?: readonly string[],
): RelatedWorkItem[] {
  if (!links?.length) return [];
  const items: RelatedWorkItem[] = [];
  for (const id of links) {
    const thing = findThing(view.scene, id);
    if (thing) {
      items.push({ id, title: thing.title, kind: "thing", thing });
      continue;
    }
    const step = view.scene.steps.find((item) => item.id === id);
    if (step) items.push({ id, title: step.title, kind: "step" });
  }
  return items;
}

function Related({
  view,
  links,
  open,
}: {
  view: LiveView;
  links?: readonly string[];
  open: PanelSelection;
}) {
  const t = useTranslations();
  const records = relatedWork(view, links);
  if (!records.length) return null;
  return (
    <section className={css.group}>
      <h3>{t("web.goalOutlines.record.relatedWork")}</h3>
      <RecordList>
        {records.map((item) => (
          <Row
            key={item.id}
            title={item.title}
            onClick={() => {
              if (item.kind === "thing") openThing(view, item.thing, open);
              else open({ kind: "step", id: item.id });
            }}
          />
        ))}
      </RecordList>
    </section>
  );
}

const agentTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function correctionKey(suggestion: Suggestion | null, recipient: string) {
  const receipt = suggestion?.receipt;
  if (!suggestion || receipt?.stage !== "read-back") return;
  return [
    suggestion.about,
    suggestion.author,
    suggestion.text,
    suggestion.revision,
    recipient,
    receipt.sent.dateTime,
    receipt.pickedUp.dateTime,
    receipt.readBack.time?.dateTime,
    receipt.readBack.text,
  ]
    .map((value) => encodeURIComponent(String(value ?? "")))
    .join(":");
}

export function SuggestionEditor({
  view,
  id,
  anchor,
  revision,
  who,
  open,
}: {
  view: LiveView;
  id: string;
  anchor: string;
  revision: number;
  who: string;
  open: PanelSelection;
}) {
  const formats = useFormats();
  const t = useTranslations();
  const [writing, setWriting] = useState<
    { kind: "suggest" } | { kind: "correct"; key: string } | null
  >(view.initialSuggestion ? { kind: "suggest" } : null);
  const [text, setText] = useState("");
  const [validated, setValidated] = useState(false);
  const rejected = validated ? suggestionError(text) : undefined;
  const refusal = useId();
  const composer = useRef<HTMLTextAreaElement>(null);
  const suggestion = view.suggestion?.about === id ? view.suggestion : null;
  const allowed = view.canSuggest;
  const allowedToChange =
    allowed && suggestion?.authorId === view.scene.readerId;
  const receipt = suggestion?.receipt;
  const localPlan =
    receipt?.stage === "addressed" && suggestion?.resultPanel === "plan";
  const resultHref =
    receipt?.stage === "addressed" &&
    (localPlan
      ? view.scene.liveHref
      : allowedRouteHref(
          view.webBase,
          view.navigation,
          receipt.result.href,
          undefined,
          { spaceId: view.scene.spaceId },
        ));
  const omittedReadBack = receipt?.stage === "addressed" && !receipt.readBack;
  const recipient = useActor(who);
  const missingRestatement = t("web.goalOutlines.record.missingRestatement", {
    name: recipient.name,
  });
  const author = useActor(suggestion?.author ?? "");
  const key = correctionKey(suggestion, who);
  const reply = suggestion?.reply;
  const outdated =
    suggestion && (suggestion.outdated || revision !== suggestion.revision);
  const canCorrect =
    allowedToChange && !outdated && !reply && key !== undefined;

  function closeEditor() {
    setWriting(null);
    setText("");
    setValidated(false);
  }

  if (
    (writing && !allowed) ||
    (writing?.kind === "correct" && (!canCorrect || writing.key !== key))
  )
    closeEditor();

  return (
    <>
      {suggestion && receipt && (
        <div className={css.suggestionReceipt}>
          {outdated && (
            <p className={css.context}>
              {t("web.goalOutlines.record.outdated")}
            </p>
          )}
          {receipt.stage === "addressed" && !resultHref ? (
            <div>
              <p>
                <PersonLine name={author.name} /> · <q>{suggestion.text}</q>
              </p>
              <p>
                {t("web.goalOutlines.record.addressed", {
                  time: receipt.time.label,
                  result: receipt.result.label,
                })}
              </p>
              {receipt.note && <p dir="auto">{receipt.note}</p>}
            </div>
          ) : (
            <ReceiptRow
              data-testid="goal-suggestion-receipt"
              author={{
                kind: "person",
                name: author.name,
                initials: author.initials,
                src: author.avatar,
              }}
              recipient={{
                name: recipient.name,
                tone: agentTones[recipient.tint ?? 2],
                harness: recipient.harness,
              }}
              suggestion={suggestion.text}
              anchor={t("web.goalOutlines.record.anchorRevision", {
                anchor: isolateText(anchor),
                revision: suggestion.revision,
              })}
              variant="trail"
              expectsReadBack={!omittedReadBack}
              receipt={
                receipt.stage === "addressed" && resultHref
                  ? {
                      ...receipt,
                      result: { ...receipt.result, href: resultHref },
                      note: omittedReadBack
                        ? receipt.note
                          ? t("web.goalOutlines.record.readBackNote", {
                              missing: missingRestatement,
                              note: receipt.note,
                            })
                          : missingRestatement
                        : receipt.note,
                    }
                  : receipt.stage === "read-back"
                    ? { ...receipt, corrected: Boolean(reply) }
                    : receipt
              }
              onWithdraw={
                allowedToChange && !outdated ? view.withdraw : undefined
              }
              onCorrect={
                canCorrect && !writing
                  ? () => {
                      setWriting({ kind: "correct", key });
                    }
                  : undefined
              }
              onClick={(event) => {
                if (
                  !localPlan ||
                  !isPlainLinkClick(event) ||
                  !(event.target instanceof Element) ||
                  event.target.closest("a")?.getAttribute("href") !== resultHref
                )
                  return;
                event.preventDefault();
                open({ kind: "plan" });
              }}
            />
          )}
          {reply && (
            <p className={css.paragraph}>
              <strong>{t("web.goalOutlines.record.reply")}</strong>{" "}
              <q dir="auto">{reply}</q>
            </p>
          )}
        </div>
      )}
      {allowed &&
        (writing ? (
          <form
            className={css.editor}
            noValidate
            onSubmit={(event) => {
              event.preventDefault();
              const error = suggestionError(text);
              if (error) {
                setValidated(true);
                composer.current?.focus();
                return;
              }
              const words = text.trim();
              if (writing.kind === "correct") {
                if (canCorrect && writing.key === key)
                  view.send(id, words, revision, "correction");
              } else {
                view.send(id, words, revision);
              }
              closeEditor();
            }}
          >
            <label>
              {t("web.goalOutlines.record.suggestOn", {
                agent: isolateText(who),
                anchor: isolateText(anchor),
                revision,
              })}
              <Textarea
                size="lg"
                required
                rows={3}
                ref={composer}
                autoFocus={writing.kind === "correct"}
                data-testid="goal-suggestion-editor"
                aria-invalid={Boolean(rejected) || undefined}
                aria-describedby={rejected ? refusal : undefined}
                value={text}
                onChange={(event) => {
                  setText(event.target.value);
                }}
              />
            </label>
            {rejected && (
              <p id={refusal} className={css.refusal} role="alert">
                {rejected === "empty"
                  ? t("web.goalOutlines.record.emptySuggestion")
                  : outlineWords.tooLong(t, { limit: formats.number(2_000) })}
              </p>
            )}
            <Button
              type="submit"
              size="page-action"
              variant="primary"
              data-testid="goal-suggestion-send"
            >
              {t("web.goalOutlines.record.send")}
            </Button>
            <Button
              type="button"
              size="page-action"
              variant="ghost"
              onClick={closeEditor}
            >
              {t("web.goalOutlines.record.cancel")}
            </Button>
          </form>
        ) : (
          <Button
            size="page-action"
            onClick={() => {
              setWriting({ kind: "suggest" });
            }}
          >
            {suggestion
              ? t("web.goalOutlines.record.suggestAgain")
              : outlineWords.suggestTo(t, { agent: isolateText(who) })}
          </Button>
        ))}
    </>
  );
}

export function CheckDetails({
  check,
  view,
  open,
}: {
  check: Check;
  view: LiveView;
  open: PanelSelection;
}) {
  const t = useTranslations();
  const records = allThings(view.scene).filter(
    (thing) => thing.check === check.id,
  );
  const evidenceHref = allowedRouteHref(
    view.webBase,
    view.navigation,
    check.evidence?.href,
    undefined,
    { spaceId: view.scene.spaceId },
  );
  return (
    <div className={css.records}>
      <p className={css.person}>
        <Pip state={check.state} size={20} /> {check.words}
      </p>
      {check.claimedBy && (
        <PersonLine
          name={check.claimedBy}
          words={(person) =>
            t.rich("web.goalOutlines.record.reportsPass", {
              person: () => person,
            })
          }
        />
      )}
      {check.decidedBy && (
        <PersonLine
          name={check.decidedBy}
          words={(person) =>
            t.rich("web.goalOutlines.record.decides", { person: () => person })
          }
        />
      )}
      {check.reset && <p className={css.paragraph}>{check.reset}</p>}
      {check.evidence && (
        <section className={css.group}>
          <h3>{outlineWords.evidence(t)}</h3>
          <p className={css.paragraph}>
            <Link
              href={check.evidence.href}
              onClick={(event) => {
                if (evidenceHref)
                  followRouteLink(event, evidenceHref, view.navigate);
              }}
            >
              {check.evidence.name}
            </Link>
          </p>
          <PersonLine name={check.evidence.source} />
        </section>
      )}
      <Related view={view} links={records.map(({ id }) => id)} open={open} />
      <SuggestionEditor
        key={check.id}
        view={view}
        id={check.id}
        anchor={t("web.goalOutlines.plan.title")}
        revision={view.scene.plan?.number ?? 1}
        who={view.scene.agent}
        open={open}
      />
    </div>
  );
}

export function RecordBody({
  thing,
  view,
  open,
  summary = true,
}: {
  thing: Thing;
  view: LiveView;
  open: PanelSelection;
  summary?: boolean;
}) {
  const t = useTranslations();
  const check = checkOf(view.scene, thing.check);
  return (
    <div className={css.records}>
      {summary && <p className={css.paragraph}>{thing.line}</p>}
      {thing.supersededBy && (
        <p className={css.paragraph}>
          {t("web.goalOutlines.record.superseded", {
            record: thing.supersededBy,
          })}
        </p>
      )}
      {thing.quote && (
        <p className={css.paragraph}>
          <q>{thing.quote}</q>
        </p>
      )}
      {thing.evidence && <p className={css.paragraph}>{thing.evidence}</p>}
      {thing.kind === "checked" && thing.href && (
        <p className={css.paragraph}>
          <Link href={thing.href}>{outlineWords.evidence(t)}</Link>
        </p>
      )}
      {thing.usedBy && (
        <PersonLine
          name={thing.usedBy}
          words={(person) =>
            t.rich("web.goalOutlines.record.usedResult", {
              person: () => person,
            })
          }
        />
      )}
      {thing.files && <FileRecords files={thing.files} />}
      {check && (
        <RecordList>
          <Row
            title={check.name}
            line={t("web.goalOutlines.record.currentCheck", {
              check: check.words,
            })}
            mark={<Pip state={check.state} size={20} />}
            onClick={() => {
              open({ kind: "check", id: check.id });
            }}
          />
        </RecordList>
      )}
      <Related view={view} links={thing.links} open={open} />
    </div>
  );
}

export function StepBody({
  step,
  view,
  open,
}: {
  step: Step;
  view: LiveView;
  open: PanelSelection;
}) {
  const formats = useFormats();
  const t = useTranslations();
  const verified = view.scene.checks.find(({ key }) => key === step.verifies);
  const check = verified ?? checkOf(view.scene, step.check);
  const blockedBy = step.blockedBy?.flatMap((reference) => {
    const task = allThings(view.scene).find(({ key }) => key === reference);
    return task ? [task.title] : [];
  });
  return (
    <div className={css.records}>
      <p className={css.paragraph}>{step.line}</p>
      {Boolean(blockedBy?.length) && (
        <p className={css.paragraph}>
          {t("web.goalOutlines.record.waitsFor", {
            tasks: formats.list(blockedBy ?? [], "comma"),
          })}
        </p>
      )}
      {step.needs && (
        <PersonLine
          name={step.needs}
          words={(person) =>
            t.rich("web.goalOutlines.record.neededForStep", {
              person: () => person,
            })
          }
        />
      )}
      {step.proposed && (
        <div className={css.target}>
          <strong>{t("web.goalOutlines.record.repair")}</strong>
          {step.repairDescription ? (
            <p className={css.paragraph}>{step.repairDescription}</p>
          ) : step.repairOf ? (
            <p className={css.paragraph}>
              {t("web.goalOutlines.record.replaces", { step: step.repairOf })}
            </p>
          ) : null}
          {step.decider && (
            <PersonLine
              name={step.decider}
              words={(person) =>
                t.rich("web.goalOutlines.record.decides", {
                  person: () => person,
                })
              }
            />
          )}
        </div>
      )}
      {check && (
        <section className={css.group}>
          {verified && <h3>{t("web.goalOutlines.record.verifies")}</h3>}
          <RecordList>
            <Row
              title={check.name}
              line={check.words}
              mark={<Pip state={check.state} size={20} />}
              onClick={() => {
                open({ kind: "check", id: check.id });
              }}
            />
          </RecordList>
        </section>
      )}
      <Related view={view} links={step.links} open={open} />
      <SuggestionEditor
        key={step.id}
        view={view}
        id={step.id}
        anchor={step.title}
        revision={step.revision ?? view.scene.plan?.number ?? 1}
        who={view.scene.agent}
        open={open}
      />
    </div>
  );
}
