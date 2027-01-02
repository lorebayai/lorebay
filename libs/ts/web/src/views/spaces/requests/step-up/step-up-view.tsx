"use client";

import type { Translate } from "@lorebay/ui/messages";
import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { AnswerOptions } from "@lorebay/ui/answer-options";
import { Button } from "@lorebay/ui/button";
import {
  isTextRead,
  ReadFirstButton,
  readFirstKey,
  TextEnd,
} from "@lorebay/ui/read-first";
import { Card } from "@lorebay/ui/card";
import { FocusedPage } from "@lorebay/ui/focused-page";
import { IconButton } from "@lorebay/ui/icon-button";
import { Logo } from "@lorebay/ui/logo";
import { isolateValues } from "@lorebay/ui/ltr-value";
import { Notice } from "@lorebay/ui/notice";
import { SheetBand } from "@lorebay/ui/sheet-band";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ArrowLeft, ChevronLeft } from "lucide-react";
import {
  useContext,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  viewStateKey,
  allowedRouteHref,
  routeIsVisible,
  followRouteLink,
  sceneRouteHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import {
  GoalDecisionNotice,
  useGoalDecisionSubmission,
  type GoalDecisionResult,
} from "../../goals/confirm-achieved/confirm-achieved-view";
import type { DecisionDetails } from "../request";
import { taskDeclineDetails } from "../../tasks/task-page/model";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { OfflineNotice } from "../../../../shell/state-view";
import {
  declineKnowledge,
  ReasonForm,
  type DecisionReason,
} from "../waiting-on-you/decision-reason";
import {
  ownAgentApprovalSettled,
  type OwnAgentApproval,
} from "../own-agent-approval/model";
import {
  OwnAgentApprovalView,
  OwnAgentByline,
} from "../own-agent-approval/own-agent-approval-view";
import { ResultVerdictActions } from "../waiting-on-you/result-verdict";
import {
  Evidence,
  goalProofAccessKey,
  Provenance,
  SheetDetails,
  TargetLink,
} from "./evidence";
import { SheetActions } from "./step-up-shell";
import {
  claimedChecks,
  canDecideKnowledge,
  canDecideResult,
  goalChangeFor,
  hasBoundDecision,
  knowledgeBindingKey,
  ruleReviewFor,
  decisionVersion,
  stepUpTermBinding,
  subjectDecisionKey,
  matchedClaimPasses,
  stepUpChannel,
  type RelayReversal,
  type RelayState,
  type StepUpDecision,
  type StepUpForm,
  type StepUpReceipt,
  type StepUpRequest,
  type StepUpState,
} from "./model";
import css from "./step-up.module.css";

type DecisionRequest = StepUpRequest & {
  subject: Exclude<StepUpRequest["subject"], { kind: "own-agent" }>;
};

export type StepUpViewProps = Omit<SceneNavigation, "spaceId" | "spaceSlug"> & {
  spaceId?: string;
  spaceSlug?: string;
  view: StepUpState;
  requestId: string;
  targetId: string;
  duplicateTaskKeys?: ReadonlySet<string>;
  phone?: boolean;
  canDecide: boolean;
  online: boolean;
  initialForm?: StepUpForm;
  focusReceipt?: boolean;
  inboxHref?: string;
  /** Drawn on a product's own request only, below the facts the product gives. */
  inboxPaneDetails?: ReactNode;
  /** Approve's accessible name on a product's own request; without one, its visible label names it. */
  approveAccessibleName?: string;
  /** The label the product registers for Approve; without one, it reads the kind's verb. */
  approveLabel?: string;
  /** The product's sentence for a refused decision. Each refusal needs an `attempt` this request hasn't used; it frees both actions. */
  refusal?: { message: string; attempt: number };
  onBack?: () => void;
  onBackToTask?: () => void;
  onRecovery?: () => void;
  onDecide: (decision: StepUpDecision) => void;
  onGoalDecision?: (
    decision: StepUpDecision,
  ) => GoalDecisionResult | Promise<GoalDecisionResult>;
  onRetract: (operation: RelayReversal) => void;
  onUndo: (operation: RelayReversal) => void;
};

export function useDecisionCapture() {
  const claimed = useRef(new Set<string>());
  const [accepted, setAccepted] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  return {
    accepted,
    claim(...keys: string[]) {
      if (keys.some((key) => claimed.current.has(key))) return false;
      for (const key of keys) claimed.current.add(key);
      setAccepted(new Set(claimed.current));
      return true;
    },
    release(...keys: string[]) {
      let changed = false;
      for (const key of keys) {
        if (claimed.current.delete(key)) changed = true;
      }
      if (changed) setAccepted(new Set(claimed.current));
    },
  };
}

export type DecisionCapture = ReturnType<typeof useDecisionCapture>;

export function Frame({
  title,
  heading,
  headingId,
  subtitle,
  status,
  back,
  who,
  beforeCard,
  topActions,
  closing,
  inFrame = false,
  hideHeader = false,
  visuallyHiddenTitle = false,
  showWordmark = true,
  className,
  children,
}: {
  title: string;
  heading?: RefObject<HTMLHeadingElement | null>;
  headingId?: string;
  subtitle?: ReactNode;
  status?: string | false;
  back?: ReactNode;
  /** Who asks, above the title. */
  who?: ReactNode;
  beforeCard?: ReactNode;
  /** Trailing action in the phone header when framed. */
  topActions?: ReactNode;
  closing?: ReactNode;
  /** Draws the card inside the app frame, centered in the free height. */
  inFrame?: boolean;
  /** Omits the back link and wordmark bar above the card. */
  hideHeader?: boolean;
  visuallyHiddenTitle?: boolean;
  showWordmark?: boolean;
  className?: string;
  children: ReactNode;
}) {
  return (
    <FocusedPage
      className={className}
      fullScreen={!inFrame}
      align={inFrame ? "center" : undefined}
      appearance="sheet"
      data-phone-header={inFrame ? "" : undefined}
      data-phone-no-dock={inFrame ? "" : undefined}
      data-phone-bleed={inFrame ? "" : undefined}
      brand={
        hideHeader
          ? undefined
          : inFrame
            ? topActions
            : showWordmark && <Logo size="lg" />
      }
      back={hideHeader ? undefined : back}
      trust={who}
      beforeCard={beforeCard}
      title={
        visuallyHiddenTitle ? (
          <VisuallyHidden
            render={
              <h1
                id={headingId}
                ref={heading}
                tabIndex={heading ? -1 : undefined}
                dir="auto"
              />
            }
          >
            {isolateValues(title)}
          </VisuallyHidden>
        ) : (
          <h1
            id={headingId}
            ref={heading}
            tabIndex={heading ? -1 : undefined}
            dir="auto"
          >
            {isolateValues(title)}
          </h1>
        )
      }
      description={subtitle}
      footer={closing}
      status={status}
    >
      <div className={css.content}>{children}</div>
    </FocusedPage>
  );
}

export function BackLink({
  href,
  onNavigate,
  task,
  iconOnly = false,
  label,
  compactPhoneLabel = false,
}: {
  href?: string;
  onNavigate?: (href: string) => void;
  /** A task's own pane goes back to the task, not to the Inbox. */
  task?: { label: string; onBack: () => void };
  iconOnly?: boolean;
  label?: string;
  compactPhoneLabel?: boolean;
}) {
  const t = useTranslations();
  const shownLabel = label ?? t("web.requestReview.shared.backToInbox");
  const look = {
    variant: "ghost",
    size: "page-action",
    className: css.back,
    leadingIcon: ArrowLeft,
  } as const;
  if (task)
    return (
      <Button {...look} onClick={task.onBack}>
        {task.label}
      </Button>
    );
  if (!href) return null;
  if (iconOnly)
    return (
      <IconButton
        icon={ArrowLeft}
        label={shownLabel}
        size="sm"
        onClick={() => {
          if (onNavigate) onNavigate(href);
          else window.location.assign(href);
        }}
      />
    );
  return (
    <Button
      {...look}
      leadingIcon={compactPhoneLabel ? undefined : ArrowLeft}
      aria-label={compactPhoneLabel ? shownLabel : undefined}
      render={<a href={href} />}
      onClick={(event) => {
        followRouteLink(event, href, onNavigate);
      }}
    >
      {compactPhoneLabel ? (
        <span className={css.backInner}>
          <ChevronLeft className={css.backChevron} aria-hidden="true" />
          <ArrowLeft className={css.backArrow} aria-hidden="true" />
          <span className={css.backLabel}>{shownLabel}</span>
        </span>
      ) : (
        shownLabel
      )}
    </Button>
  );
}

function Loading() {
  const t = useTranslations();
  return (
    <main aria-busy className={css.loadingPage}>
      <VisuallyHidden render={<h1 />}>
        {t("web.stepUpView.stepUpView.loading")}
      </VisuallyHidden>
      <VisuallyHidden role="status">
        {t("web.stepUpView.stepUpView.loading")}
      </VisuallyHidden>
      <Card className={css.loading} aria-hidden="true">
        <Skeleton className={css.loadingTitle} />
        <div className={css.loadingByline}>
          <Skeleton shape="block" />
          <Skeleton />
        </div>
        <Skeleton shape="block" />
        <Skeleton shape="block" />
        <Skeleton shape="block" />
      </Card>
    </main>
  );
}

export function Receipt({
  receipt,
  focusWhenOpened,
  live,
  tone = "success",
}: {
  receipt: StepUpReceipt;
  focusWhenOpened?: RefObject<boolean>;
  live?: boolean;
  tone?: "success" | "info";
}) {
  const t = useTranslations();
  const notice = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (focusWhenOpened?.current) notice.current?.focus();
  }, [focusWhenOpened]);
  return (
    <div
      className={css.receipt}
      role={live ? "status" : undefined}
      tabIndex={focusWhenOpened || live ? -1 : undefined}
      ref={notice}
    >
      <Notice tone={tone} title={receipt.title}>
        <p>
          {receipt.actor && (
            <>
              {t.rich("web.requestReview.shared.by", {
                name: receipt.actor.name,
                hasChannel: receipt.channel ? "yes" : "no",
                channel: receipt.channel ?? "",
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })}
              {" · "}
            </>
          )}
          <time dateTime={receipt.dateTime}>{receipt.time}</time>
        </p>
      </Notice>
      {receipt.detail && <p>{receipt.detail}</p>}
    </div>
  );
}

function reasonFor(t: Translate, request: DecisionRequest): DecisionReason {
  const { kind } = request.subject;
  const submitKind = kind === "goal-change" ? "goalChange" : kind;
  const label = t("web.stepUpView.stepUpView.reasonLabel", { kind });
  const submit = t("web.stepUpView.stepUpView.reasonSubmit", {
    kind: submitKind,
  });
  return {
    label,
    variant: kind === "goal" ? "required" : "optional",
    options: kind === "rule" ? declineKnowledge(t) : [],
    submit,
  };
}

function DecisionScreen({
  request,
  receipt,
  initialForm,
  focusReceipt,
  phone = false,
  navigation,
  webBase = "",
  duplicateTaskKeys,
  onDecide,
  onGoalDecision,
  goalSubmission,
  decisionAccepted,
  claimDecision,
  inboxHref,
  onBackToTask,
  canDecide,
  online,
  onRecovery,
}: Pick<
  StepUpViewProps,
  | "initialForm"
  | "focusReceipt"
  | "phone"
  | "navigation"
  | "webBase"
  | "duplicateTaskKeys"
  | "onDecide"
  | "onGoalDecision"
  | "inboxHref"
  | "onBackToTask"
  | "canDecide"
  | "online"
  | "onRecovery"
> & {
  request: DecisionRequest;
  goalSubmission?: ReturnType<typeof useGoalDecisionSubmission>;
  decisionAccepted: boolean;
  claimDecision: () => boolean;
  receipt?: StepUpReceipt;
}) {
  const t = useTranslations();
  const { subject } = request;
  const rule = ruleReviewFor(request);
  const goalChange = goalChangeFor(request);
  const readKey = readFirstKey(
    "step-up",
    request.target.spaceId,
    request.id,
    subject.kind,
    subject.kind === "result"
      ? `${subject.taskId}:${String(subject.result.task.result.version)}`
      : subject.kind === "rule"
        ? (rule?.knowledge.binding.hash ?? subject.title)
        : subject.kind === "goal-change"
          ? subject.proposalId
          : (request.claim ?? subject.title),
  );
  function permits(action: "confirm" | "declined" | "changes") {
    switch (subject.kind) {
      case "result": {
        const operation = {
          confirm: "accept_task",
          changes: "return_task",
          declined: "decline_task",
        } as const;
        return canDecideResult(
          subject.authority,
          request.id,
          subject.taskId,
          subject.boundVersion,
          operation[action],
          true,
        );
      }
      case "rule":
        return (
          !!rule &&
          action !== "changes" &&
          canDecideKnowledge(
            rule.knowledge,
            action === "confirm" ? "approve_knowledge" : "decline_knowledge",
            true,
          )
        );
      case "goal-change":
        if (!goalChange || action === "changes") return false;
        return action === "confirm"
          ? hasBoundDecision(
              subject.decisions,
              "approve_goal",
              { goal: goalChange.targetId, version: subject.boundVersion },
              true,
            )
          : hasBoundDecision(
              subject.decisions,
              "decline_goal",
              { goal: goalChange.targetId },
              true,
            );
      case "gate":
        return (
          action !== "changes" &&
          (!subject.authority ||
            (subject.authority.requestId === request.id &&
              hasBoundDecision(
                subject.authority.decisions,
                action === "confirm" ? "approve_request" : "decline_request",
                { version: subject.authority.version },
                true,
              )))
        );
      default:
        return action !== "changes";
    }
  }
  const mayConfirm = permits("confirm");
  const mayReturn = permits("changes");
  const mayDecline = permits("declined");
  const [editor, setEditor] = useState(
    initialForm ? { form: initialForm, focusOnOpen: false } : null,
  );
  const form =
    (editor?.form === "changes" && mayReturn) ||
    (editor?.form === "decline" && mayDecline)
      ? editor.form
      : null;
  const [passed, setPassed] = useState<ReadonlySet<string>>(() => new Set());
  const decline = useRef<HTMLButtonElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const submitted = decisionAccepted || !!goalSubmission?.pending;
  const disabled = !canDecide || !online || submitted;
  const passes =
    subject.kind === "goal" ? matchedClaimPasses(subject.preview, passed) : [];
  const outstanding =
    subject.kind === "goal"
      ? claimedChecks(subject.preview).length - passes.length
      : 0;
  const [refusal, setRefusal] = useState(false);
  const agentGone =
    subject.kind === "result" && subject.result.task.agent_active === false;
  const title = receipt
    ? submitted
      ? subject.title
      : t("web.stepUpView.stepUpView.alreadyDecided")
    : form === "decline" && "declineTitle" in subject
      ? subject.declineTitle
      : form === "changes" && subject.kind === "result"
        ? agentGone
          ? t("web.stepUpView.stepUpView.goneChangesTitle")
          : subject.changesTitle
        : subject.title;
  const consequence =
    form === "changes"
      ? agentGone
        ? undefined
        : t.rich("web.stepUpView.stepUpView.changesConsequence", {
            name: request.asker.name,
            bdi: (chunks) => <bdi>{chunks}</bdi>,
          })
      : form === "decline" && subject.kind === "result"
        ? t("web.stepUpView.stepUpView.declineResultConsequence")
        : form ||
            (subject.kind === "goal" && subject.preview.effects.length > 0)
          ? undefined
          : agentGone
            ? t("web.stepUpView.stepUpView.closesResult")
            : isolateValues(subject.consequence);

  const focusOnOpen = !!onBackToTask;
  useLayoutEffect(() => {
    if (focusOnOpen) heading.current?.focus({ preventScroll: true });
  }, [focusOnOpen]);
  useLayoutEffect(() => {
    if (receipt && (submitted || focusReceipt)) heading.current?.focus();
  }, [focusReceipt, receipt, submitted]);

  function decide(
    action: Exclude<StepUpDecision["action"], "answered">,
    reason?: string,
    details?: DecisionDetails,
  ) {
    if (
      disabled ||
      receipt ||
      !permits(action) ||
      (action === "confirm" && outstanding > 0)
    )
      return;
    const decline =
      subject.kind === "result" && action === "declined"
        ? taskDeclineDetails(
            details,
            request.target.objectKey ?? "",
            duplicateTaskKeys,
          )
        : undefined;
    if (subject.kind === "result" && action === "declined" && !decline) {
      setRefusal(true);
      return;
    }
    const intent: StepUpDecision = {
      requestId: request.id,
      action,
      channel: stepUpChannel(t, request.openedFrom),
      version: decisionVersion(subject),
      knowledge: rule?.knowledge.binding,
      taskId: subject.kind === "result" ? subject.taskId : undefined,
      proposalId:
        subject.kind === "goal-change" ? subject.proposalId : undefined,
      operation:
        subject.kind === "rule"
          ? action === "confirm"
            ? "approve_knowledge"
            : "decline_knowledge"
          : subject.kind === "result"
            ? action === "confirm"
              ? "accept_task"
              : action === "changes"
                ? "return_task"
                : "decline_task"
            : subject.kind === "goal-change"
              ? action === "confirm"
                ? "approve_goal"
                : "decline_goal"
              : subject.kind === "gate"
                ? action === "confirm"
                  ? "approve_request"
                  : "decline_request"
                : subject.kind === "goal"
                  ? action === "confirm"
                    ? "confirm_goal"
                    : "not_yet_goal"
                  : undefined,
      binding: stepUpTermBinding(subject),
      termsVersion:
        subject.kind === "goal-change" ? subject.termsVersion : undefined,
      ...(subject.kind === "goal" && action === "confirm" ? { passes } : {}),
      reason:
        action === "declined" && subject.kind === "result"
          ? undefined
          : reason || undefined,
      details: decline ?? details,
    };
    if (goalSubmission) {
      goalSubmission.submit(() => {
        if (onGoalDecision) return onGoalDecision(intent);
        onDecide(intent);
      });
    } else if (claimDecision()) {
      onDecide(intent);
    }
  }

  function setForm(form: StepUpForm | null) {
    setEditor(form ? { form, focusOnOpen: true } : null);
  }

  return (
    <Frame
      title={title}
      heading={heading}
      status={receipt?.title}
      back={
        <BackLink
          href={inboxHref}
          onNavigate={navigation.onNavigate}
          task={
            onBackToTask && {
              label: t("web.stepUpView.stepUpView.backToTask"),
              onBack: onBackToTask,
            }
          }
        />
      }
      who={
        <Provenance
          request={request}
          navigation={navigation}
          showTargetKey={subject.kind !== "gate"}
        />
      }
    >
      {!online && canDecide && !receipt && (
        <OfflineNotice onRetry={onRecovery}>
          {t("web.stepUpView.stepUpView.offlineDecide")}
        </OfflineNotice>
      )}
      <section
        className={css.decision}
        aria-label={t("web.stepUpView.stepUpView.decidingLabel")}
      >
        <Evidence
          request={request}
          phone={phone}
          base={webBase}
          navigation={navigation}
          passed={passed}
          mayCheck={canDecide && !receipt}
          disabled={disabled}
          onCheck={(id, checked) => {
            setPassed((current) => {
              const next = new Set(current);
              if (checked) next.add(id);
              else next.delete(id);
              return next;
            });
          }}
          why={
            request.claim && (
              <figure className={css.claim}>
                <figcaption>
                  {t("web.stepUpView.stepUpView.claim", {
                    name: `\u2068${request.asker.name}\u2069`,
                  })}
                </figcaption>{" "}
                <blockquote>
                  <q dir="auto">{isolateValues(request.claim)}</q>
                </blockquote>
              </figure>
            )
          }
          details={
            request.openedFrom && (
              <p>
                {t("web.requestReview.shared.openedFrom", {
                  from: request.openedFrom,
                })}
              </p>
            )
          }
        />
      </section>
      {receipt ? (
        <Receipt receipt={receipt} />
      ) : !(canDecide && (mayConfirm || mayReturn || mayDecline)) ? (
        <p className={css.next}>{t("web.stepUpView.stepUpView.readOnly")}</p>
      ) : (
        <>
          <GoalDecisionNotice outcome={goalSubmission?.outcome} />
          {refusal && (
            <Notice tone="danger" role="alert">
              {t("web.stepUpView.stepUpView.duplicateRefusal")}
            </Notice>
          )}
          {consequence && (
            <p className={css.next} dir="auto">
              {consequence}
            </p>
          )}
          <TextEnd textKey={readKey} />
          {subject.kind === "result" ? (
            <ResultVerdictActions
              asker={subject.result.task.agent.name}
              agentGone={agentGone}
              phone={phone}
              actionSize="page-action"
              footer={SheetActions}
              focused={{
                disabled,
                currentTaskKey: request.target.objectKey,
                focusOnOpen: editor?.focusOnOpen,
              }}
              mode={form}
              onModeChange={setForm}
              acceptLabel={subject.confirm}
              canAccept={mayConfirm}
              textKey={readKey}
              canRequestChanges={mayReturn}
              canDecline={mayDecline}
              editorKeys={{
                decline: String(subject.result.task.result.version),
                changes: String(subject.result.task.result.version),
              }}
              currentTaskKey={request.target.objectKey}
              onDecide={(verdict, reason, _pointer, details) => {
                decide(
                  verdict === "accepted" ? "confirm" : verdict,
                  reason,
                  details,
                );
              }}
            />
          ) : form ? (
            <ReasonForm
              form={reasonFor(t, request)}
              phone={phone}
              actionSize="page-action"
              footer={SheetActions}
              focused={{ disabled, focusOnOpen: editor?.focusOnOpen }}
              send={(reason, choice) => {
                decide(
                  "declined",
                  reason,
                  subject.kind === "rule"
                    ? {
                        reasonChoice: choice.selectedId,
                        reasonText: choice.text,
                      }
                    : undefined,
                );
              }}
              cancel={() => {
                setForm(null);
                requestAnimationFrame(() => decline.current?.focus());
              }}
            />
          ) : (
            <>
              {mayConfirm && outstanding > 0 && (
                <p className={css.count}>
                  {t("web.stepUpView.stepUpView.toCheck", {
                    count: outstanding,
                  })}
                </p>
              )}
              <SheetActions>
                {mayConfirm && (
                  <ReadFirstButton
                    textKey={readKey}
                    variant="primary"
                    size="page-action"
                    disabled={disabled || outstanding > 0}
                    onClick={() => {
                      if (!isTextRead(readKey)) return;
                      decide("confirm");
                    }}
                  >
                    {subject.confirm}
                  </ReadFirstButton>
                )}
                {mayDecline && (
                  <Button
                    ref={decline}
                    variant="secondary"
                    size="page-action"
                    disabled={disabled}
                    onClick={() => {
                      setForm("decline");
                    }}
                  >
                    {t(
                      subject.kind === "goal"
                        ? "web.stepUpView.stepUpView.notYet"
                        : "web.stepUpView.stepUpView.decline",
                    )}
                  </Button>
                )}
              </SheetActions>
            </>
          )}
        </>
      )}
    </Frame>
  );
}

function OwnAgentScreen({
  request,
  approval,
  receipt,
  focusReceipt,
  phone = false,
  inboxHref,
  inboxPaneDetails,
  approveLabel,
  approveAccessibleName,
  refusal,
  navigation,
  canDecide,
  online,
  onDecide,
  onRecovery,
  decisionAccepted,
  claimDecision,
}: Pick<
  StepUpViewProps,
  | "focusReceipt"
  | "phone"
  | "inboxHref"
  | "inboxPaneDetails"
  | "approveLabel"
  | "approveAccessibleName"
  | "refusal"
  | "navigation"
  | "canDecide"
  | "online"
  | "onDecide"
  | "onRecovery"
> & {
  request: StepUpRequest;
  approval: OwnAgentApproval;
  receipt?: StepUpReceipt;
  decisionAccepted: boolean;
  claimDecision: () => boolean;
}) {
  const t = useTranslations();
  const heading = useRef<HTMLHeadingElement>(null);
  const channel = stepUpChannel(t, request.openedFrom);
  const open = !receipt && !ownAgentApprovalSettled(approval);
  const disabled = !canDecide || !online || !open;

  useLayoutEffect(() => {
    if (receipt && focusReceipt) heading.current?.focus();
  }, [focusReceipt, receipt]);

  return (
    <Frame
      title={approval.title}
      heading={heading}
      // The receipt is its own live region, so the frame adds none.
      status={false}
      back={
        inboxHref && (
          <BackLink href={inboxHref} onNavigate={navigation.onNavigate} />
        )
      }
      who={
        <div className={css.ownAgentAsk}>
          <p>{request.target.title}</p>
          <OwnAgentByline approval={approval} />
        </div>
      }
    >
      {!online && canDecide && open && (
        <OfflineNotice onRetry={onRecovery}>
          {t("web.stepUpView.stepUpView.offlineDecide")}
        </OfflineNotice>
      )}
      <OwnAgentApprovalView
        approval={approval}
        headingRef={heading}
        presentation="step-up"
        phone={phone}
        approveLabel={approveLabel}
        approveAccessibleName={approveAccessibleName}
        details={inboxPaneDetails}
        resolution={
          receipt ? (
            <Receipt receipt={receipt} live />
          ) : !canDecide ? (
            <p className={css.next}>
              {t("web.stepUpView.stepUpView.readOnly")}
            </p>
          ) : undefined
        }
        disabled={disabled}
        deciding={decisionAccepted}
        error={open && canDecide ? refusal?.message : undefined}
        errorKey={refusal?.attempt}
        onApprove={() => {
          if (!disabled && claimDecision())
            onDecide({ requestId: request.id, channel, action: "confirm" });
        }}
        onDecline={(reason) => {
          if (!disabled && claimDecision())
            onDecide({
              requestId: request.id,
              channel,
              action: "declined",
              reason,
            });
        }}
      />
    </Frame>
  );
}

function RelayScreen({
  view,
  navigation,
  inboxHref,
  online,
  canDecide,
  onDecide,
  onRetract,
  onUndo,
  onRecovery,
  onAccept,
  submitted,
}: Pick<
  StepUpViewProps,
  | "inboxHref"
  | "online"
  | "navigation"
  | "canDecide"
  | "onDecide"
  | "onRetract"
  | "onUndo"
  | "onRecovery"
> & {
  view: RelayState;
  onAccept: (run: () => void) => void;
  submitted: boolean;
}) {
  const t = useTranslations();
  const { state, question, relay } = view;
  const action = useRef<HTMLButtonElement>(null);
  const acted = useRef(false);
  const disabled = !canDecide || !online || submitted;
  const reversal = { requestId: question.id, decisionId: relay.decisionId };

  function submit(run: () => void) {
    onAccept(() => {
      acted.current = true;
      run();
    });
  }

  useLayoutEffect(() => {
    if (acted.current) action.current?.focus();
  }, [state]);

  return (
    <Frame
      title={question.title}
      back={
        state !== "taken-back" && (
          <BackLink href={inboxHref} onNavigate={navigation.onNavigate} />
        )
      }
      who={<Provenance request={question} navigation={navigation} />}
    >
      {!online && canDecide && state !== "answered" && (
        <OfflineNotice onRetry={onRecovery}>
          {t("web.stepUpView.stepUpView.offlineAnswer")}
        </OfflineNotice>
      )}
      {view.state === "answered" ? (
        <Receipt receipt={view.receipt} focusWhenOpened={acted} />
      ) : (
        <SheetBand
          role="region"
          aria-label={t("web.stepUpView.stepUpView.answerLabel")}
        >
          {state === "relayed" ? (
            <>
              <p>
                <strong>
                  {t("web.stepUpView.stepUpView.answeredReading", {
                    reading: relay.reading,
                  })}
                </strong>
              </p>
              <p className={css.author}>
                {t.rich("web.stepUpView.stepUpView.inChatRelayedBy", {
                  agent: () => (
                    <AgentMark
                      name={relay.agent.name}
                      bareName={relay.agent.bareName}
                      harness={relay.agent.harness}
                      tone={relay.agent.tone}
                      badge="corner"
                    />
                  ),
                })}
                <time dateTime={relay.dateTime}>{relay.time}</time>
              </p>
              <dl className={css.replies}>
                <div>
                  <dt>
                    {t("web.stepUpView.stepUpView.replyBy", {
                      name: `\u2068${relay.actor.name}\u2069`,
                    })}
                  </dt>
                  <dd>
                    <q dir="auto">{relay.reply}</q>
                  </dd>
                </div>
                <div>
                  <dt>
                    {t("web.stepUpView.stepUpView.readItAs", {
                      agent: `\u2068${relay.agent.name}\u2069`,
                    })}
                  </dt>
                  <dd>
                    <q dir="auto">{relay.reading}</q>
                  </dd>
                </div>
              </dl>
            </>
          ) : (
            <p role="status">
              {state === "taken-back" ? (
                <strong>{t("web.stepUpView.stepUpView.takenBack")}</strong>
              ) : (
                t("web.stepUpView.stepUpView.waitingAgain")
              )}
            </p>
          )}
        </SheetBand>
      )}
      <SheetDetails>
        {question.openedFrom && (
          <p>
            {t("web.requestReview.shared.openedFrom", {
              from: question.openedFrom,
            })}
          </p>
        )}
      </SheetDetails>
      {canDecide && state === "relayed" && (
        <SheetActions>
          <Button
            ref={action}
            size="page-action"
            disabled={disabled}
            onClick={() => {
              submit(() => {
                onRetract(reversal);
              });
            }}
          >
            {t("web.stepUpView.stepUpView.notMe")}
          </Button>
        </SheetActions>
      )}
      {canDecide && state === "taken-back" && (
        <SheetActions>
          <Button
            ref={action}
            size="page-action"
            disabled={disabled}
            onClick={() => {
              submit(() => {
                onUndo(reversal);
              });
            }}
          >
            {t("web.stepUpView.stepUpView.undo")}
          </Button>
        </SheetActions>
      )}
      {canDecide && state === "reopened" && (
        <OpenQuestionActions
          key={viewStateKey(
            question.id,
            ...question.options.map(({ id, label }) => viewStateKey(id, label)),
          )}
          question={question}
          disabled={disabled}
          focusOnOpen={acted}
          send={(answer) => {
            submit(() => {
              onDecide({
                requestId: question.id,
                action: "answered",
                version: question.version,
                answer,
                channel: stepUpChannel(t, question.openedFrom),
              });
            });
          }}
        />
      )}
    </Frame>
  );
}

function OpenQuestionActions({
  question,
  disabled,
  focusOnOpen,
  send,
}: {
  question: RelayState["question"];
  disabled: boolean;
  focusOnOpen: RefObject<boolean>;
  send: (
    answer: Extract<StepUpDecision, { action: "answered" }>["answer"],
  ) => void;
}) {
  const t = useTranslations();
  const ownAnswer = {
    id: "own",
    label: t("web.stepUpView.stepUpView.writeOwnAnswer"),
    own: true as const,
  };
  const [selection, setSelection] = useState<string>();
  // Kept until the question is answered, so a failed send costs no words.
  const [draft, setDraft] = useState("");
  const options = useRef<HTMLDivElement>(null);
  const confirm = useRef<HTMLButtonElement>(null);
  const returningTo = useRef<string>(undefined);
  const picked = question.options.find(({ id }) => id === selection);

  useLayoutEffect(() => {
    if (selection) {
      confirm.current?.focus();
      return;
    }
    const buttons = Array.from(
      options.current?.querySelectorAll<HTMLElement>("[data-answer-option]") ??
        [],
    );
    const previous = returningTo.current;
    returningTo.current = undefined;
    if (previous)
      buttons
        .find((button) => button.dataset.answerOption === previous)
        ?.focus();
    else if (focusOnOpen.current) buttons[0]?.focus();
  }, [selection, focusOnOpen]);

  if (picked)
    return (
      <>
        <p className={css.next}>
          {t("web.stepUpView.stepUpView.sendQuestion", {
            label: `\u2068${picked.label}\u2069`,
          })}
        </p>
        <SheetActions>
          <Button
            ref={confirm}
            size="page-action"
            variant="primary"
            disabled={disabled}
            onClick={() => {
              if (!disabled) send({ optionId: picked.id });
            }}
          >
            {t("web.stepUpView.stepUpView.confirmAnswer")}
          </Button>
          <Button
            size="page-action"
            variant="secondary"
            onClick={() => {
              returningTo.current = picked.id;
              setSelection(undefined);
            }}
          >
            {t("web.stepUpView.stepUpView.back")}
          </Button>
        </SheetActions>
      </>
    );

  return (
    <div ref={options} className={css.questionOptions}>
      <AnswerOptions
        options={[...question.options, ownAnswer]}
        disabled={disabled}
        canSendWrittenAnswer={!disabled}
        variant="stacked"
        shortcuts={false}
        labels={{
          ownAnswerSubmit: t("web.stepUpView.stepUpView.sendAnswer"),
        }}
        draft={draft}
        onDraftChange={setDraft}
        keepOpenOnPick
        initialState={draft ? { kind: "editor", option: ownAnswer } : undefined}
        onPick={({ option, text }) => {
          if (disabled) return;
          if (text !== undefined) send({ text });
          else setSelection(option.id);
        }}
      />
    </div>
  );
}

const namespaceTargets = ["namespace", "members", "member"] as const;
const spaceTargets = ["space", "goals", "tasks", "knowledge"] as const;

type StepUpScope = {
  base: string;
  visible: boolean;
  canRead: boolean;
  canDecide: boolean;
  inboxHref?: string;
  targetHref?: string;
  spaceId?: string;
  proofAccessKey?: string;
};

export function useStepUpScope(props: StepUpViewProps): StepUpScope {
  const frameBase = useContext(FrameWebBase);
  const base = props.webBase ?? frameBase;
  const { navigation, spaceId, spaceSlug, namespace, view } = props;
  const visible = routeIsVisible(navigation, "step_up_link");
  const inboxHref = allowedRouteHref(
    base,
    navigation,
    props.inboxHref,
    "inbox",
    { selectNamespace: true },
  );
  const unresolved = {
    base,
    visible,
    inboxHref,
    canRead: false,
    canDecide: false,
  };
  if (
    !visible ||
    !("request" in view || "question" in view || "target" in view)
  )
    return unresolved;
  if (!namespace || namespace !== navigation.namespace) return unresolved;

  const request =
    "request" in view
      ? view.request
      : "question" in view
        ? view.question
        : undefined;
  const target =
    request?.target ?? ("target" in view ? view.target : undefined);
  if (
    !target ||
    (request &&
      (request.namespace !== namespace || request.id !== props.requestId))
  )
    return unresolved;

  const subject = "request" in view ? view.request.subject : undefined;
  if (target.objectId !== undefined && target.objectId !== props.targetId)
    return unresolved;

  const namespaceSubject =
    subject?.kind === "removal" || subject?.kind === "own-agent";
  const namespaceHref =
    namespaceSubject || (!request && !target.spaceId && !target.section)
      ? allowedRouteHref(base, navigation, target.href, namespaceTargets, {
          params: { namespace },
        })
      : undefined;
  if (namespaceSubject || namespaceHref) {
    return {
      ...unresolved,
      targetHref: namespaceHref,
      canRead: !!namespaceHref,
      canDecide:
        !!namespaceHref &&
        props.canDecide &&
        (subject?.kind !== "own-agent" ||
          subject.approval.id === props.requestId),
    };
  }

  if (
    !spaceId ||
    !spaceSlug ||
    (target.spaceId !== undefined && target.spaceId !== spaceId)
  )
    return unresolved;

  const requiredSection =
    subject?.kind === "goal" || subject?.kind === "goal-change"
      ? "goals"
      : subject?.kind === "result"
        ? "tasks"
        : subject?.kind === "rule"
          ? "knowledge"
          : undefined;
  const { objectKey: key } = target;
  if (
    requiredSection &&
    ((target.section !== undefined && target.section !== requiredSection) ||
      target.spaceId !== spaceId ||
      !target.objectId ||
      (requiredSection !== "knowledge" && !key))
  )
    return unresolved;
  if (
    subject?.kind === "result" &&
    (subject.taskId !== props.targetId ||
      subject.boundVersion !== subject.result.task.result.version)
  )
    return unresolved;

  const section = requiredSection ?? target.section;
  const sectionRoutes = {
    goals: key ? "goal" : (["space", "goals"] as const),
    tasks: key ? "task" : (["space", "tasks"] as const),
    knowledge: "knowledge",
  } as const;
  const routes = section
    ? sectionRoutes[section]
    : key
      ? (["goal", "task"] as const)
      : spaceTargets;
  const targetHref = allowedRouteHref(base, navigation, target.href, routes, {
    spaceId,
    params: {
      namespace,
      space: spaceSlug,
      ...(key && routes !== "knowledge" ? { key } : {}),
    },
  });
  const canReadWithoutLink =
    target.href === undefined &&
    target.spaceId === spaceId &&
    !!target.objectId &&
    (routes === "goal" || routes === "task") &&
    !!sceneRouteHref(
      base,
      { navigation, namespace, spaceId, spaceSlug },
      routes,
      key,
    );
  if (!targetHref && !canReadWithoutLink) return unresolved;

  return {
    ...unresolved,
    spaceId,
    targetHref,
    canRead: true,
    canDecide:
      props.canDecide &&
      !!navigation.permissions?.has("write_content") &&
      (subject?.kind !== "goal" ||
        subject.revision === subject.preview.revision),
    proofAccessKey:
      subject?.kind === "goal"
        ? goalProofAccessKey(base, navigation, spaceId, subject.preview)
        : undefined,
  };
}

export function StepUpView(input: StepUpViewProps) {
  const capture = useDecisionCapture();
  return <CapturedStepUpView {...input} capture={capture} />;
}

export function CapturedStepUpView({
  capture,
  ...input
}: StepUpViewProps & { capture: DecisionCapture }) {
  const t = useTranslations();
  const scope = useStepUpScope(input);
  const { view, phone, navigation } = input;
  const { base, inboxHref, targetHref } = scope;
  const subject = "request" in view ? view.request.subject : undefined;
  const goalSubmission = useGoalDecisionSubmission(
    viewStateKey(
      input.namespace,
      input.spaceId,
      input.targetId,
      input.requestId,
      "goal-confirmation",
      subject?.kind === "goal" ? subject.revision : undefined,
    ),
  );
  const relay =
    "question" in view &&
    Number.isInteger(view.question.version) &&
    view.question.version > 0 &&
    view.relay.decisionId
      ? view
      : undefined;
  const relayScope =
    relay &&
    viewStateKey(
      input.namespace,
      input.spaceId,
      input.targetId,
      relay.question.id,
      relay.question.version,
    );
  const relayKey =
    scope.canRead &&
    relay &&
    viewStateKey(
      relayScope,
      relay.state,
      relay.state === "relayed" || relay.state === "taken-back"
        ? relay.relay.decisionId
        : undefined,
    );
  const canDecide = scope.canDecide && (!("question" in view) || !!relayKey);
  const [operation, setOperation] = useState<{
    key: string;
    accepted: boolean;
  }>();
  const capturedOperation = useRef<typeof operation>(undefined);
  if (relayKey && operation?.key !== relayKey)
    setOperation({ key: relayKey, accepted: false });

  const ownRequestKey =
    "request" in view && view.request.subject.kind === "own-agent"
      ? viewStateKey(input.namespace, view.request.id)
      : undefined;
  const attempt = input.refusal?.attempt;
  const [attempts, setAttempts] = useState<Readonly<Record<string, number>>>(
    {},
  );
  // A cleared refusal must not bring back a used claim key, which would lock both actions.
  if (
    ownRequestKey &&
    attempt !== undefined &&
    attempts[ownRequestKey] !== attempt
  )
    setAttempts({ ...attempts, [ownRequestKey]: attempt });

  function acceptRelay(run: () => void) {
    if (
      !canDecide ||
      !input.online ||
      !operation ||
      operation.key !== relayKey ||
      operation.accepted ||
      capturedOperation.current === operation
    )
      return;
    capturedOperation.current = operation;
    setOperation({ ...operation, accepted: true });
    run();
  }

  const onBack = input.onBackToTask ?? (inboxHref ? input.onBack : undefined);
  const props = { ...input, webBase: base, canDecide, inboxHref, onBack };
  const unavailable = () => (
    <AddressStateView
      state="no-access"
      outside="decision"
      phone={phone}
      onBack={onBack}
    />
  );
  if (!scope.visible) return unavailable();

  switch (view.state) {
    case "loading":
      return <Loading />;
    case "offline":
      return (
        <AddressStateView
          state="offline"
          outside="decision"
          onRetry={view.onRetry}
          detail={t("web.stepUpView.stepUpView.offlineLoad")}
        />
      );
    case "not-yours":
    case "not-found":
    case "no-access":
      return (
        <AddressStateView
          state="unknown"
          outside="decision"
          phone={phone}
          onBack={onBack}
        />
      );
  }
  if (!scope.canRead) return unavailable();

  switch (view.state) {
    case "withdrawn":
    case "stale":
      return (
        <Frame
          title={t(
            view.state === "withdrawn"
              ? "web.stepUpView.stepUpView.withdrawnTitle"
              : "web.stepUpView.stepUpView.staleTitle",
          )}
          back={
            <BackLink href={inboxHref} onNavigate={navigation.onNavigate} />
          }
          who={
            <p className={css.who}>
              <TargetLink
                target={{ ...view.target, href: targetHref }}
                navigation={navigation}
              />
            </p>
          }
        >
          <Notice tone="stale">{view.detail}</Notice>
        </Frame>
      );
    case "pending":
    case "decided": {
      const { request } = view;
      const { subject } = request;
      const scoped = {
        ...request,
        target: { ...request.target, href: targetHref },
      };
      const subjectKey = subjectDecisionKey(subject);
      const key = viewStateKey(
        input.namespace,
        input.spaceId,
        input.targetId,
        request.id,
        canDecide,
        scope.proofAccessKey,
        subject.kind,
        subjectKey,
      );
      if (subject.kind === "own-agent") {
        const commandKey = viewStateKey(
          input.namespace,
          request.id,
          subject.kind,
          ownRequestKey && attempts[ownRequestKey],
        );
        return (
          <OwnAgentScreen
            key={key}
            {...props}
            request={scoped}
            approval={subject.approval}
            receipt={view.state === "decided" ? view.receipt : undefined}
            decisionAccepted={capture.accepted.has(commandKey)}
            claimDecision={() => capture.claim(commandKey)}
          />
        );
      }
      const rule = ruleReviewFor(request);
      const receipt =
        view.state === "decided" &&
        (subject.kind !== "rule" ||
          (rule &&
            view.receipt.knowledge &&
            knowledgeBindingKey(rule.knowledge.binding) ===
              knowledgeBindingKey(view.receipt.knowledge)))
          ? view.receipt
          : undefined;
      const version = decisionVersion(subject);
      const termsKey =
        version === undefined &&
        (subject.kind === "gate" || subject.kind === "removal")
          ? subjectKey
          : undefined;
      const commandKey = viewStateKey(
        input.namespace,
        subject.kind === "removal" ? undefined : input.spaceId,
        input.targetId,
        request.id,
        subject.kind,
        version,
        termsKey,
        subject.kind === "goal-change" ? subject.proposalId : undefined,
        rule && knowledgeBindingKey(rule.knowledge.binding),
      );
      return (
        <DecisionScreen
          key={key}
          {...props}
          request={{ ...scoped, subject }}
          goalSubmission={subject.kind === "goal" ? goalSubmission : undefined}
          decisionAccepted={capture.accepted.has(commandKey)}
          claimDecision={() => capture.claim(commandKey)}
          canDecide={props.canDecide && (view.state !== "decided" || !!receipt)}
          receipt={receipt}
        />
      );
    }
    case "relayed":
    case "taken-back":
    case "reopened":
    case "answered":
      return (
        <RelayScreen
          key={relayScope}
          {...props}
          onAccept={acceptRelay}
          submitted={
            operation?.key === relayKey && operation?.accepted === true
          }
          view={{
            ...view,
            question: {
              ...view.question,
              target: { ...view.question.target, href: targetHref },
            },
          }}
        />
      );
  }
}
