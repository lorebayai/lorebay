import { useTranslations } from "#translator";
import { TaskResultReview, TaskReviewActions } from "./task-result-review";
export { ReviewEvidence } from "./task-result-review";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Icon } from "@lorebay/ui/icon";
import { TaskLink as Link } from "./frame";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { Check } from "lucide-react";
import { useState } from "react";
import { ApprovalControls } from "./approval";
import css from "./decision.module.css";
import { Mark, Name } from "./frame";
import { isAskForReader, offerWords, type Ask, type Scene } from "./model";
import { QuestionDetails } from "./request-details";
import {
  ReadOnlyTaskRequestDetail,
  TaskQuestionControls,
  TaskRequestPager,
} from "./task-request-controls";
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
              Returning version {version} to {scene.agent}.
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
                    !isAskForReader(scene.ask, scene.viewer)
                  )
                }
                confirmation={standalone || view.phone}
                version={version}
                named={!!view.nameVerdictVersion}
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
                {view.nameVerdictVersion && version > 1
                  ? `Accepting version ${String(version)}`
                  : "Accepting this result"}
                {standalone ? " tells " : " closes this review and tells "}
                {scene.agent}.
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
      <p className={css.line}>{prompt.hint}</p>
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
  return <TaskQuestionControls view={view} ask={ask} />;
}

function Receipt({ view }: { view: TaskView }) {
  if (!view.receipt) return null;
  return (
    <div className={css.receipt}>
      <Icon icon={Check} />
      <span role="status" tabIndex={-1} data-decision-receipt="">
        {view.receipt}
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
  const t = useTranslations();
  const ask = view.decisionAsk;
  const readOnlyAsk =
    !ask &&
    !view.receipt &&
    (view.scene.ask?.kind === "answer" || view.scene.ask?.kind === "approval")
      ? view.scene.ask
      : undefined;
  const shownAsk = ask ?? readOnlyAsk;
  const forReader = shownAsk
    ? isAskForReader(shownAsk, view.scene.viewer)
    : false;
  const first = shownAsk?.answerer?.split(" ")[0];
  return (
    <section
      className={css.foot}
      data-phone={view.phone || undefined}
      aria-label={
        ask && (!view.answerRecord || view.undoable)
          ? ask.kind === "verdict" && !view.canAnswer
            ? (view.waitingOnReviewer ?? "Waiting for reviewer")
            : ask.kind === "prompt"
              ? offerWords(t, view.scene.kind)
              : ask.blocking === false
                ? ask.kind === "answer"
                  ? t("web.tasks.openQuestion")
                  : t("web.tasks.openRequest")
                : "Waiting on you"
          : readOnlyAsk
            ? readOnlyAsk.blocking === false
              ? readOnlyAsk.kind === "answer"
                ? t("web.tasks.openQuestion")
                : t("web.tasks.openRequest")
              : forReader
                ? "Waiting on you"
                : first
                  ? `Waiting on ${first}`
                  : "Waiting for a decision"
            : view.taskConflictNotice && !view.receipt
              ? view.requestOutcomeKind === "pending"
                ? "Still waiting"
                : "Already updated"
              : "Sent"
      }
    >
      <Receipt view={view} />
      {view.taskConflictNotice && (
        <OutcomeLine
          outcome={{
            kind: view.requestOutcomeKind ?? "refused",
            message: view.taskConflictNotice,
          }}
        />
      )}
      {shownAsk && view.requestPager && (
        <TaskRequestPager {...view.requestPager} phone={view.phone} />
      )}
      {shownAsk && (
        <div className={css.footAsk} key={shownAsk.id}>
          <div className={css.question}>
            <Mark name={shownAsk.who} size="md" />
            <div>
              <h2 tabIndex={-1} data-waiting-title="">
                {shownAsk.kind === "answer" ? (
                  <QuestionDetails
                    ask={shownAsk}
                    answer={ask ? view.answerRecord?.words : undefined}
                  >
                    <q>{shownAsk.title}</q>
                  </QuestionDetails>
                ) : shownAsk.kind === "approval" ? (
                  <q>{shownAsk.title}</q>
                ) : (
                  shownAsk.title
                )}
              </h2>
              <p>
                <span>
                  {shownAsk.from ? (
                    <Link href={shownAsk.from.href}>{shownAsk.from.title}</Link>
                  ) : (
                    <>
                      <Name
                        name={shownAsk.who}
                        label={shownAsk.name}
                        harness={shownAsk.harness}
                      />{" "}
                      {shownAsk.verb}
                    </>
                  )}
                  {shownAsk.age && `, ${shownAsk.age} ago`}
                  {readOnlyAsk &&
                    (forReader
                      ? view.availability === "read-only"
                        ? " · Read-only"
                        : " · View only"
                      : first
                        ? ` · Waiting on ${first}`
                        : " · Waiting for a decision")}
                </span>
              </p>
            </div>
          </div>
          {ask ? (
            <Controls view={view} ask={ask} inline />
          ) : (
            <ReadOnlyTaskRequestDetail
              ask={shownAsk}
              unavailableReason={view.unavailableReason}
              availability={view.availability}
            />
          )}
        </div>
      )}
    </section>
  );
}
