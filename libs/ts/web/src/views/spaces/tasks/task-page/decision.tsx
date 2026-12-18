import { viewStateKey } from "../../../../shell/route-navigation";
import { TaskResultReview, TaskReviewActions } from "./task-result-review";
export { ReviewEvidence } from "./task-result-review";
import { AnswerOptions } from "@lorebay/ui/answer-options";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Icon } from "@lorebay/ui/icon";
import { TaskLink as Link } from "./frame";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Check } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { ApprovalControls } from "./approval";
import css from "./decision.module.css";
import { Mark, Name, Named, useTaskActor } from "./frame";
import type { Ask, Scene } from "./model";
import { QuestionDetails } from "./request-details";
import type { TaskView } from "./use-task";

export function CompactVerdictEffect({ scene }: { scene: Scene }) {
  return (
    <p className={css.line}>
      {scene.agent} hears at its next call. {scene.sponsor} gets the verdict.
    </p>
  );
}

export function Verdict({
  view,
  onLeave,
  inline,
  standalone,
}: {
  view: TaskView;
  onLeave?: () => void;
  inline?: boolean;
  standalone?: boolean;
}) {
  const { canAccept, scene, version, acceptanceAuthority, latestVersion } =
    view;
  const mode =
    view.mode === "changes" || view.mode === "decline" ? view.mode : null;
  return (
    <>
      {!mode && (
        <TaskResultReview
          presentation="task-decision"
          view={view}
          onLeave={onLeave}
          inline={inline}
        />
      )}
      {view.stale ? (
        <>
          <OutcomeLine
            outcome={{
              kind: "refused",
              message:
                view.verdictConflict?.kind === "version_changed"
                  ? view.verdictConflict.message
                  : `Nothing was recorded. ${
                      latestVersion === undefined
                        ? "A newer result version is available."
                        : `The result is at version ${String(latestVersion)}.`
                    } The answer was for version ${String(
                      view.verdictConflict?.fromVersion ??
                        view.staleFromVersion ??
                        version,
                    )}.`,
            }}
          />
          <div className={css.stack} data-phone={view.phone || undefined}>
            <Button
              variant="primary"
              size={view.buttonSize}
              onClick={view.latest}
            >
              {latestVersion === undefined
                ? "Review latest version"
                : `Review version ${String(latestVersion)}`}
            </Button>
            {(view.phone || standalone) && (
              <Button
                variant="ghost"
                size={view.buttonSize}
                onClick={() => {
                  if (onLeave) onLeave();
                  else if (standalone) view.closeVerdictDialog();
                  else view.openDecision(false);
                }}
              >
                Dismiss
              </Button>
            )}
          </div>
        </>
      ) : (
        <>
          {!mode &&
            !canAccept &&
            scene.word !== "Accepted" &&
            view.verdict !== "accepted" && (
              <p className={css.line}>
                {version > 0 ? `Version ${String(version)}. ` : ""}
                {acceptanceAuthority ||
                  "An owner or admin of this space may accept it."}
              </p>
            )}
          {mode === "changes" && version > 0 && (
            <p className={css.line}>
              Returning version {version} to <Name name={scene.agent} />.
            </p>
          )}
          {mode === "decline" && version > 0 && (
            <p className={css.line}>Declining version {version}.</p>
          )}
          <div
            className={css.verdictActions}
            data-phone={view.phone || undefined}
            data-request-phone-pane={mode && view.phone ? true : undefined}
          >
            <OutcomeLine
              outcome={
                !mode && view.decisionError
                  ? { kind: "refused", message: view.decisionError }
                  : undefined
              }
            />
            {view.canDecideResult && (
              <TaskReviewActions
                key={view.resultEditorKey}
                editorKeys={{
                  changes: view.resultEditorKey,
                  decline: view.resultEditorKey,
                }}
                asker={scene.agent}
                currentTaskKey={scene.key}
                phone={view.phone}
                disabled={view.pendingVerdict}
                error={mode ? view.decisionError : undefined}
                onClearError={view.clearDecisionError}
                stacked={!inline}
                fill={inline}
                compactTaskKey={view.embedded ? scene.key : undefined}
                alternate={
                  !!(
                    view.embedded &&
                    scene.ask?.answerer &&
                    scene.ask.answerer !== scene.viewer
                  )
                }
                confirmation={standalone || view.phone}
                version={
                  view.nameVerdictVersion && version > 0 ? version : undefined
                }
                canAccept={canAccept && scene.word !== "Accepted"}
                canRequestChanges={scene.word !== "Returned"}
                mode={mode}
                onModeChange={(form) => {
                  view.setMode(form ?? "ask");
                }}
                onCancel={
                  standalone
                    ? () => {
                        view.closeVerdictDialog();
                      }
                    : undefined
                }
                onDecide={view.decide}
              />
            )}
          </div>
          {!mode &&
            (canAccept || view.embedded) &&
            (view.embedded ? (
              <CompactVerdictEffect scene={scene} />
            ) : (
              <p className={css.line}>
                {view.nameVerdictVersion && version > 0
                  ? `Accepting version ${String(version)}`
                  : "Accepting this result"}
                {standalone ? " tells " : " closes this review and tells "}
                <Name name={scene.agent} />.
              </p>
            ))}
        </>
      )}
    </>
  );
}

function Prompt({ view, ask }: { view: TaskView; ask: Ask }) {
  const [shown, setShown] = useState(false);
  const [manual, setManual] = useState<string>();
  const [manualAttempt, setManualAttempt] = useState(0);
  const { prompt } = ask;
  if (!prompt) return null;
  return (
    <>
      <div className={css.stack} data-phone={view.phone || undefined}>
        <CopyButton
          variant="primary"
          size={view.buttonSize}
          text={prompt.text}
          label={prompt.button}
          copiedLabel="Copied"
          failureAnnouncement=""
          onResult={(result) => {
            setManual(result === "failed" ? prompt.text : undefined);
            if (result === "failed") {
              setManualAttempt((attempt) => attempt + 1);
              setShown(true);
            }
          }}
        />
        <Button
          size={view.buttonSize}
          aria-expanded={shown}
          onClick={() => {
            setShown(!shown);
          }}
        >
          {shown ? "Hide the prompt" : "Show the prompt"}
        </Button>
      </div>
      {manual === prompt.text ? (
        <ManualCopy
          key={manualAttempt}
          hidden={!shown}
          label="Task prompt to copy by hand"
          value={prompt.text}
        />
      ) : (
        shown && <p className={css.prompt}>{prompt.text}</p>
      )}
      <p className={css.line}>
        <Named>{prompt.hint}</Named>
      </p>
    </>
  );
}

export function Controls({
  view,
  ask,
  onLeave,
  inline,
}: {
  view: TaskView;
  ask: Ask;
  onLeave?: () => void;
  inline?: boolean;
}) {
  if (ask.kind === "verdict")
    return <Verdict view={view} onLeave={onLeave} inline={inline} />;
  if (ask.kind === "prompt") return <Prompt view={view} ask={ask} />;
  if (ask.kind === "approval")
    return <ApprovalControls view={view} ask={ask} />;
  return <QuestionOptions view={view} ask={ask} />;
}

function QuestionOptions({ view, ask }: { view: TaskView; ask: Ask }) {
  const answer = view.answerRecord;
  const actor = useTaskActor(ask.who);
  const receipt = useRef<HTMLSpanElement>(null);
  const options = useRef<HTMLDivElement>(null);
  const shouldFocus = useRef(false);
  useEffect(() => {
    if (!shouldFocus.current) return;
    shouldFocus.current = false;
    if (answer) receipt.current?.focus({ preventScroll: true });
    else
      options.current?.querySelector("button")?.focus({ preventScroll: true });
  }, [answer]);

  return (
    <div className={css.stack}>
      <OutcomeLine
        outcome={
          view.requestError
            ? { kind: "refused", message: view.requestError }
            : undefined
        }
      />
      <div className={css.questionOptions}>
        <div
          ref={options}
          inert={Boolean(answer)}
          data-resolved={Boolean(answer) || undefined}
        >
          <AnswerOptions
            key={viewStateKey(
              ask.id,
              ask.version,
              ...(ask.options?.map(({ id, label }) =>
                viewStateKey(id, label),
              ) ?? []),
            )}
            asker={
              view.embedded ? { name: ask.who, tint: actor?.tint } : ask.who
            }
            variant="stacked"
            className={css.options}
            data-phone={view.phone || undefined}
            options={[
              ...(ask.options ?? []),
              { id: "own", label: "Write my own answer" },
            ]}
            labels={{ ownAnswerSubmit: "Send answer" }}
            onPick={({ option, text }) => {
              shouldFocus.current = true;
              if (text !== undefined) view.answer(ask, { text });
              else if (option.id !== "own")
                view.answer(ask, { optionId: option.id, hold: true });
            }}
          />
        </div>
        {answer && (
          <div className={css.answerReceipt}>
            <span
              ref={receipt}
              role="status"
              tabIndex={-1}
              data-decision-receipt=""
              title={
                answer.due === undefined
                  ? `${view.scene.viewer} · ${answer.date} · ${answer.channel}`
                  : undefined
              }
            >
              Answered {answer.words}
              {answer.due === undefined && (
                <VisuallyHidden>
                  {view.scene.viewer} · {answer.date} · {answer.channel}
                </VisuallyHidden>
              )}
            </span>
            {view.undoable && (
              <>
                <span aria-hidden="true">·</span>
                <Button
                  variant="ghost"
                  size={view.buttonSize}
                  className={css.undo}
                  onClick={() => {
                    shouldFocus.current = true;
                    view.undo();
                  }}
                >
                  Undo
                </Button>
              </>
            )}
          </div>
        )}
      </div>
    </div>
  );
}

function Receipt({ view }: { view: TaskView }) {
  if (!view.receipt) return null;
  return (
    <div className={css.receipt}>
      <Icon icon={Check} />
      <span role="status" tabIndex={-1} data-decision-receipt="">
        <Named>{view.receipt}</Named>
      </span>
      {view.undoable && (
        <Button
          variant="ghost"
          size={view.buttonSize}
          className={css.undo}
          data-phone={view.phone || undefined}
          onClick={view.undo}
        >
          Undo
        </Button>
      )}
    </div>
  );
}

/** The decision pinned under the work, where no column fits beside it. */
export function Foot({ view }: { view: TaskView }) {
  const ask = view.decisionAsk;
  return (
    <section
      className={css.foot}
      data-phone={view.phone || undefined}
      aria-label={
        ask && (!view.answerRecord || view.undoable)
          ? ask.kind === "verdict" && !view.canAnswer
            ? (view.waitingOnReviewer ?? "Waiting for reviewer")
            : "Waiting on you"
          : "Sent"
      }
    >
      <Receipt view={view} />
      {ask && (
        <div className={css.footAsk} key={ask.id}>
          <div className={css.question}>
            <Mark name={ask.who} size="md" />
            <div>
              <h2 tabIndex={-1} data-waiting-title="">
                {ask.kind === "answer" ? (
                  <QuestionDetails ask={ask} answer={view.answerRecord?.words}>
                    <q>{ask.title}</q>
                  </QuestionDetails>
                ) : ask.kind === "approval" ? (
                  <q>{ask.title}</q>
                ) : (
                  ask.title
                )}
              </h2>
              <p>
                <span>
                  {ask.from ? (
                    <Link href={ask.from.href}>{ask.from.title}</Link>
                  ) : (
                    <>
                      <Name name={ask.who} label={ask.name} /> {ask.verb}
                    </>
                  )}
                  {ask.age && `, ${ask.age} ago`}
                </span>
              </p>
            </div>
          </div>
          <Controls view={view} ask={ask} inline />
        </div>
      )}
    </section>
  );
}
