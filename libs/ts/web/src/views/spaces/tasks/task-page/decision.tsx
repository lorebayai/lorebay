import { personFirstName } from "@lorebay/ui/person-initials";
import { useTranslations } from "#translator";
import { useReadFirstVersion } from "@lorebay/ui/read-first";
import { resultReadKey } from "../../requests/read-first-keys";
import { revealUnreadPart, unreadResultPart } from "./result-read";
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
  const t = useTranslations();
  return (
    <p className={css.line}>
      {t.rich("web.tasks.taskReview.compactVerdictEffect", {
        agent: scene.agent,
        sponsor: scene.sponsor,
        bdi: (chunks) => <bdi>{chunks}</bdi>,
      })}
    </p>
  );
}

type VerdictProps = {
  view: TaskView;
  onLeave?: () => void;
  inline?: boolean;
  standalone?: boolean;
};

function SheetVerdict(props: VerdictProps) {
  useReadFirstVersion();
  return <Verdict {...props} />;
}

function Verdict({ view, onLeave, inline, standalone }: VerdictProps) {
  const t = useTranslations();
  const { canAccept, scene, version, acceptanceAuthority, latestVersion } =
    view;
  const isSheet = view.layout === "sheet";
  const unread = unreadResultPart(view, version);
  const mode =
    view.mode === "changes" || view.mode === "decline" ? view.mode : null;
  const isAccepted = scene.status === "accepted";
  const isReturned = scene.status === "returned";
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
                  : t("web.tasks.taskReview.staleVersionMessage", {
                      hasLatest: latestVersion === undefined ? "no" : "yes",
                      latest: latestVersion ?? 0,
                      from:
                        view.verdictConflict?.fromVersion ??
                        view.staleFromVersion ??
                        version,
                    }),
            }}
          />
          <div className={css.stack} data-phone={view.phone || undefined}>
            <Button
              variant="primary"
              size={view.buttonSize}
              onClick={view.latest}
            >
              {latestVersion === undefined
                ? t("web.tasks.taskReview.reviewLatestVersion")
                : t("web.tasks.taskReview.reviewVersion", {
                    version: latestVersion,
                  })}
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
                {t("web.tasks.taskPage.dismiss")}
              </Button>
            )}
          </div>
        </>
      ) : (
        <>
          {!mode &&
            !canAccept &&
            !isAccepted &&
            view.verdict !== "accepted" && (
              <p className={css.line}>
                {version > 0
                  ? t("web.tasks.taskReview.versionPrefix", { version })
                  : ""}
                {acceptanceAuthority ||
                  t("web.tasks.taskReview.spaceAcceptanceAuthority")}
              </p>
            )}
          {mode === "changes" && version > 0 && (
            <p className={css.line}>
              {t.rich("web.tasks.taskReview.returningVersionTo", {
                version,
                agent: scene.agent,
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
          )}
          {mode === "decline" && version > 0 && (
            <p className={css.line}>
              {t("web.tasks.taskReview.decliningVersion", { version })}
            </p>
          )}
          <div
            className={css.verdictActions}
            data-phone={view.phone || undefined}
            data-request-phone-pane={mode && view.phone ? true : undefined}
          >
            <OutcomeLine
              outcome={
                view.verdictStatus ??
                (!mode && view.decisionError
                  ? { kind: "refused", message: view.decisionError }
                  : undefined)
              }
            />
            {view.canDecideResult && (
              <TaskReviewActions
                key={view.resultEditorKey}
                keptAs={`${scene.id}:${String(version)}`}
                textKey={
                  unread?.key ??
                  (isSheet
                    ? undefined
                    : resultReadKey(view.spaceId, scene.id, version))
                }
                needsRest={isSheet && Boolean(unread)}
                restLabel={
                  isSheet ? t("web.tasks.taskReview.readTheRest") : undefined
                }
                onShowRest={
                  isSheet && unread
                    ? () => {
                        revealUnreadPart(view, unread, version);
                      }
                    : undefined
                }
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
                canAccept={canAccept && !isAccepted}
                canRequestChanges={!isReturned}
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
                {t.rich("web.tasks.taskReview.acceptingEffect", {
                  namedVersion:
                    view.nameVerdictVersion && version > 1 ? "yes" : "no",
                  version,
                  standalone: standalone ? "yes" : "no",
                  agent: scene.agent,
                  bdi: (chunks) => <bdi>{chunks}</bdi>,
                })}
              </p>
            ))}
        </>
      )}
    </>
  );
}

function Prompt({ view, ask }: { view: TaskView; ask: Ask }) {
  const t = useTranslations();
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
          copiedLabel={t("web.tasks.taskPage.copied")}
          persistFailure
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
          {t(
            shown
              ? "web.tasks.taskPage.hidePrompt"
              : "web.tasks.taskPage.showPrompt",
          )}
        </Button>
      </div>
      {manual === prompt.text ? (
        <ManualCopy
          key={manualAttempt}
          hidden={!shown}
          label={t("web.tasks.taskPage.taskPromptCopyFallback")}
          value={prompt.text}
          hideFailurePrefix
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
  initialDeclining,
}: {
  view: TaskView;
  ask: Ask;
  onLeave?: () => void;
  inline?: boolean;
  initialDeclining?: boolean;
}) {
  if (ask.kind === "verdict") {
    const Review = view.layout === "sheet" ? SheetVerdict : Verdict;
    return <Review view={view} onLeave={onLeave} inline={inline} />;
  }
  if (ask.kind === "prompt") return <Prompt view={view} ask={ask} />;
  if (ask.kind === "approval")
    return (
      <ApprovalControls
        view={view}
        ask={ask}
        initialDeclining={initialDeclining}
        onCancelDecline={initialDeclining ? onLeave : undefined}
      />
    );
  return <TaskQuestionControls view={view} ask={ask} onCloseSheet={onLeave} />;
}

function Receipt({ view }: { view: TaskView }) {
  const t = useTranslations();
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
          {t("web.tasks.taskPage.undo")}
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
  const first = personFirstName(shownAsk?.answerer ?? "") || undefined;
  return (
    <section
      className={css.foot}
      data-phone={view.phone || undefined}
      aria-label={
        ask && (!view.answerRecord || view.undoable)
          ? ask.kind === "verdict" && !view.canAnswer
            ? (view.waitingOnReviewer ??
              t("web.tasks.taskReview.waitingForReviewer"))
            : ask.kind === "prompt"
              ? offerWords(t, view.scene.kind)
              : ask.blocking === false
                ? ask.kind === "answer"
                  ? t("web.tasks.openQuestion")
                  : t("web.tasks.openRequest")
                : t("web.tasks.taskReview.waitingOnYou")
          : readOnlyAsk
            ? readOnlyAsk.blocking === false
              ? readOnlyAsk.kind === "answer"
                ? t("web.tasks.openQuestion")
                : t("web.tasks.openRequest")
              : forReader
                ? t("web.tasks.taskReview.waitingOnYou")
                : first
                  ? t("web.tasks.taskReview.waitingOnPerson", { name: first })
                  : t("web.tasks.taskPage.waitingForDecision")
            : view.taskConflictNotice && !view.receipt
              ? t(
                  view.requestOutcomeKind === "pending"
                    ? "web.tasks.taskPage.stillWaiting"
                    : "web.tasks.taskPage.alreadyUpdated",
                )
              : t("web.tasks.taskPage.sent")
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
            <Mark
              name={shownAsk.who}
              bareName={shownAsk.bareName}
              harness={shownAsk.harness}
              size="md"
            />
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
                  {t.rich("web.tasks.taskPage.decisionMeta", {
                    fromTask: shownAsk.from ? "yes" : "no",
                    kind:
                      shownAsk.kind === "approval" ||
                      shownAsk.kind === "answer" ||
                      shownAsk.kind === "verdict"
                        ? shownAsk.kind
                        : "other",
                    verb: shownAsk.verb,
                    hasAge: shownAsk.age ? "yes" : "no",
                    age: shownAsk.age ?? "",
                    access: !readOnlyAsk
                      ? "none"
                      : forReader
                        ? view.availability === "read-only"
                          ? "readOnly"
                          : "viewOnly"
                        : first
                          ? "waitingPerson"
                          : "waitingDecision",
                    name: first ?? "",
                    from: () =>
                      shownAsk.from ? (
                        <Link href={shownAsk.from.href}>
                          {shownAsk.from.title}
                        </Link>
                      ) : null,
                    who: () => (
                      <Name
                        name={shownAsk.who}
                        bareName={shownAsk.bareName}
                        label={shownAsk.name}
                        harness={shownAsk.harness}
                      />
                    ),
                  })}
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
