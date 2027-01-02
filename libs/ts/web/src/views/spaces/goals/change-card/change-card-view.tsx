"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { CheckPip, type CheckPipState } from "@lorebay/ui/check-pips";
import { PlainTextDiff } from "@lorebay/ui/diff-view";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Input } from "@lorebay/ui/input";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { StatusLabel } from "@lorebay/ui/status-label";
import { Textarea } from "@lorebay/ui/textarea";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useFormats } from "@lorebay/ui/format";
import { ChevronDown, Ellipsis } from "lucide-react";
import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  viewStateKey,
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { ReasonDecision } from "../confirm-achieved/reason-decision";
import { Cancel, DecisionShell } from "../decision-shell/decision-shell";
import type { DecisionReview } from "../../../../api/decision-review";
import { isReleased } from "../../../../capabilities";
import {
  goalChangeKey,
  hasBoundDecision,
  type BoundRequestAuthority,
} from "../../requests/step-up/model";
import {
  useDecisionCapture,
  type DecisionCapture,
} from "../../requests/step-up/step-up-view";
import css from "../decision-shell/decision-shell.module.css";
import cardCss from "./change-card-view.module.css";

const goalHealth = {
  on_track: "on",
  at_risk: "risk",
  off_track: "off",
  blocked_goal: "blocked",
  update_missing: "missing",
  proposed: "proposed",
} as const;

const checkStates: Record<
  NonNullable<
    Extract<DecisionReview, { kind: "goal" }>["change"]["preview"]
  >["checks"][number]["state"],
  CheckPipState
> = {
  passed: "passed",
  failed: "failed",
  claimed_pass: "says",
  not_checked: "unchecked",
};

const isolate = (value: string) => `\u2068${value}\u2069`;

interface ProposedGoalChange {
  version: number;
  currentDue: string;
  due: string;
  checkId: string;
  checkTitle?: string;
  currentWording: string;
  wording: string;
}

type GoalChangeReview = Extract<DecisionReview, { kind: "goal" }>;
type Edits = { due: string; wording: string };
type ReviewedEdits = {
  basedOnVersion: number;
  edits: Edits;
  review: GoalChangeReview;
  authority?: BoundRequestAuthority;
  handoffHref?: string;
};

export interface ChangeCardViewProps extends SceneNavigation {
  goalKey: string;
  goalId?: string;
  requestId: string;
  changeScope: {
    spaceId: string;
    goalKey: string;
    requestId: string;
    proposalId?: string;
  };
  mayDecide: boolean;
  authority?: BoundRequestAuthority;
  handoffHref?: string;
  goal: string;
  context?: ReactNode;
  proposer: string;
  change: ProposedGoalChange;
  review?: GoalChangeReview;
  onPreview?: (
    version: number,
    edits: Edits,
  ) => ReviewedEdits | undefined | Promise<ReviewedEdits | undefined>;
  rationale: string;
  effect: string;
  stale?: string;
  revised?: string;
  chatHint?: string;
  phone: boolean;
  onClose: () => void;
  onApprove: (version: number, edits?: Edits) => void;
  onDecline: (version: number, reason: string) => void;
}

function permissionsFor(
  authority: BoundRequestAuthority | undefined,
  requestId: string,
  goalId: string | undefined,
  version: number | undefined,
) {
  if (
    !goalId ||
    !version ||
    !authority ||
    authority.targetId !== goalId ||
    authority.requestId !== requestId ||
    authority.version !== version
  )
    return;
  const bound = { goal: goalId, version };
  const approve = hasBoundDecision(
    authority.decisions,
    "approve_goal",
    bound,
    false,
  );
  const decline = hasBoundDecision(
    authority.decisions,
    "decline_goal",
    { goal: goalId },
    false,
  );
  return {
    approve,
    decline,
    approveWithProof:
      !approve &&
      hasBoundDecision(authority.decisions, "approve_goal", bound, true),
  };
}

export function ChangeCardView(props: ChangeCardViewProps) {
  const frameBase = useContext(FrameWebBase);
  const capture = useDecisionCapture();
  const { change, changeScope, spaceId, requestId, goalKey, navigation } =
    props;
  const base = props.webBase ?? frameBase;
  if (
    !sceneRouteHref(base, props, "goal", goalKey) ||
    changeScope.spaceId !== spaceId ||
    changeScope.goalKey !== goalKey ||
    changeScope.requestId !== requestId
  )
    return null;
  const review =
    props.review?.change.id === changeScope.proposalId &&
    props.review?.change.version === change.version &&
    change.version > 0
      ? props.review
      : undefined;
  const active =
    !props.stale &&
    !!review &&
    props.mayDecide &&
    navigation.permissions?.has("write_content");
  const authority = active ? props.authority : undefined;
  const permissions = permissionsFor(
    authority,
    requestId,
    props.goalId,
    review?.change.version,
  );
  const commandScope = viewStateKey(
    sceneScopeKey(props, requestId),
    props.goalId,
    changeScope.proposalId,
  );
  const key = viewStateKey(
    sceneScopeKey(props, requestId),
    props.goalId,
    permissions?.approve,
    permissions?.decline,
    permissions?.approveWithProof,
    changeScope.proposalId,
    review && goalChangeKey(review.change),
    change.version,
    change.currentDue,
    change.currentWording,
    change.due,
    change.wording,
  );
  return (
    <ScopedChangeCard
      key={key}
      {...props}
      review={review}
      authority={authority}
      webBase={base}
      capture={capture}
      commandScope={commandScope}
    />
  );
}

function ScopedChangeCard({
  requestId,
  goalId,
  spaceId,
  navigation,
  webBase = "",
  authority,
  handoffHref,
  goal,
  context,
  proposer,
  change,
  review,
  onPreview,
  rationale,
  effect,
  stale,
  revised,
  chatHint,
  phone,
  onClose,
  onApprove,
  onDecline,
  capture,
  commandScope,
}: ChangeCardViewProps & { capture: DecisionCapture; commandScope: string }) {
  const t = useTranslations();
  const format = useFormats();
  const [mode, setMode] = useState<"read" | "edit" | "decline">("read");
  const [due, setDue] = useState(change.due);
  const [wording, setWording] = useState(change.wording);
  const [preview, setPreview] = useState(false);
  const [reviewed, setReviewed] = useState<ReviewedEdits>();
  const [previewError, setPreviewError] = useState(false);
  const [loadingPreview, setLoadingPreview] = useState(false);
  const previewRequest = useRef(0);
  const previewButton = useRef<HTMLButtonElement>(null);
  const [returning, setReturning] = useState(false);
  const [origin] = useState(() =>
    typeof document !== "undefined" &&
    document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null,
  );
  const decline = useRef<HTMLButtonElement>(null);
  const moreTriggerRef = useRef<HTMLButtonElement>(null);
  const deadlineRef = useRef<HTMLInputElement>(null);
  const focusOnModeChange = useRef<"deadline" | "more" | null>(null);
  useEffect(() => {
    if (mode === "edit" && focusOnModeChange.current === "deadline") {
      focusOnModeChange.current = null;
      deadlineRef.current?.focus({ preventScroll: true });
    } else if (mode === "read" && focusOnModeChange.current === "more") {
      focusOnModeChange.current = null;
      (moreTriggerRef.current?.isConnected
        ? moreTriggerRef.current
        : decline.current
      )?.focus({ preventScroll: true });
    }
  }, [mode]);
  const editing = mode === "edit";
  const draft = { due, wording: wording.trim() };
  const altered =
    draft.due !== change.due || draft.wording !== change.wording.trim();
  const reviewedDraft =
    reviewed?.basedOnVersion === change.version &&
    reviewed.edits.due === draft.due &&
    reviewed.edits.wording === draft.wording &&
    reviewed.review.change.id === review?.change.id &&
    reviewed.review.change.version > 0
      ? reviewed
      : undefined;
  const decisionReview = editing && altered ? reviewedDraft?.review : review;
  const commandKey = viewStateKey(commandScope, change.version);
  const editedCommandKey = viewStateKey(
    commandScope,
    decisionReview?.change.version,
  );
  const submitted =
    capture.accepted.has(commandKey) || capture.accepted.has(editedCommandKey);
  const basePermissions = permissionsFor(
    authority,
    requestId,
    goalId,
    review?.change.version,
  );
  const mayEdit = basePermissions?.approve || basePermissions?.approveWithProof;
  const permissions =
    editing && altered
      ? permissionsFor(
          mayEdit ? reviewedDraft?.authority : undefined,
          requestId,
          goalId,
          decisionReview?.change.version,
        )
      : basePermissions;
  const proofHref =
    permissions?.approveWithProof && isReleased("step_up", navigation.released)
      ? allowedRouteHref(
          webBase,
          navigation,
          editing && altered ? reviewedDraft?.handoffHref : handoffHref,
          ["request_link", "goal_link", "step_up_link"],
          { spaceId },
        )
      : undefined;
  const readOnly =
    submitted ||
    (!editing && !mayEdit && !basePermissions?.decline && !proofHref);
  function resetPreview() {
    previewRequest.current += 1;
    setReviewed(undefined);
    setPreviewError(false);
    setLoadingPreview(false);
    setPreview(false);
  }
  async function showPreview() {
    if (submitted && editing) return;
    if (preview) {
      setPreview(false);
      return;
    }
    if (!editing || !altered || reviewedDraft) {
      setPreview(true);
      return;
    }
    if (!onPreview || loadingPreview || !draft.due || !draft.wording) return;
    const run = ++previewRequest.current;
    setLoadingPreview(true);
    setPreviewError(false);
    let response: ReviewedEdits | undefined;
    try {
      response = await onPreview(change.version, draft);
    } catch {
      response = undefined;
    }
    if (run !== previewRequest.current) return;
    setLoadingPreview(false);
    if (
      !response ||
      response.basedOnVersion !== change.version ||
      response.edits.due !== draft.due ||
      response.edits.wording !== draft.wording ||
      response.review.change.id !== review?.change.id ||
      response.review.change.version <= 0
    ) {
      setPreviewError(true);
      return;
    }
    setReviewed(response);
    setPreview(true);
  }
  const buttonSize = phone ? "touch" : "lg";
  if (!submitted && basePermissions?.decline && mode === "decline")
    return (
      <ReasonDecision
        title={t("web.goals.changeCard.declineTitle")}
        context={goal}
        label={t("web.goals.changeCard.whyDecline")}
        submit={t("web.goals.changeCard.declineSubmit")}
        hint={t("web.goals.changeCard.declineHint", {
          proposer: isolate(proposer),
        })}
        phone={phone}
        optional
        onClose={onClose}
        onCancel={() => {
          setReturning(true);
          setMode("read");
        }}
        onSend={(reason) => {
          if (capture.claim(commandKey)) onDecline(change.version, reason);
        }}
      />
    );
  const approveButton = (permissions?.approve || (editing && !proofHref)) && (
    <Button
      size={buttonSize}
      variant="primary"
      disabled={
        !permissions?.approve ||
        !decisionReview ||
        (editing && (!draft.wording || !draft.due))
      }
      onClick={() => {
        if (
          !permissions?.approve ||
          !decisionReview ||
          !capture.claim(commandKey, editedCommandKey)
        )
          return;
        onApprove(
          decisionReview.change.version,
          editing && altered ? draft : undefined,
        );
      }}
    >
      {editing
        ? t("web.goals.changeCard.approveEdits")
        : t("web.goals.changeCard.approveVersion")}
    </Button>
  );
  const proofButton = proofHref && (
    <Button
      size={buttonSize}
      variant="primary"
      render={<a href={proofHref} />}
      onClick={(event) => {
        followRouteLink(event, proofHref, navigation.onNavigate);
      }}
    >
      {t("web.goals.changeCard.continueToApproval")}
    </Button>
  );
  const headerActions =
    mayEdit && !editing && !submitted ? (
      <Menu presentation={phone ? "sheet" : "popover"}>
        <MenuTrigger
          render={
            <IconButton
              ref={moreTriggerRef}
              icon={Ellipsis}
              size={phone ? "touch" : "md"}
              label={t("web.goals.changeCard.moreActions")}
            />
          }
        />
        <MenuContent align="end">
          <MenuItem
            value="edit"
            onSelect={() => {
              resetPreview();
              focusOnModeChange.current = "deadline";
              setMode("edit");
            }}
          >
            {t("web.goals.changeCard.editThenApprove")}
          </MenuItem>
        </MenuContent>
      </Menu>
    ) : undefined;
  const shownDue = editing ? due : change.due;
  const shownWording = editing ? wording : change.wording;
  const effectLines =
    decisionReview && decisionReview.change.effects.length > 0
      ? decisionReview.change.effects
      : effect
        ? [effect]
        : [];
  const previewData = decisionReview?.change.preview;
  return (
    <DecisionShell
      title={t("web.goals.changeCard.questionTitle", {
        goal: isolate(goal),
      })}
      context={context}
      contextFirst
      headerActions={headerActions}
      phone={phone}
      answer={phone}
      onClose={onClose}
      initialFocus={returning ? () => decline.current : undefined}
      returnFocus={origin}
      actionHint={!stale && !editing ? chatHint : undefined}
      actions={
        readOnly ? (
          <Button size={buttonSize} onClick={onClose}>
            {t("web.goals.changeCard.close")}
          </Button>
        ) : editing ? (
          <>
            <Cancel
              phone={phone}
              onClick={() => {
                resetPreview();
                focusOnModeChange.current = "more";
                setMode("read");
                setDue(change.due);
                setWording(change.wording);
              }}
            />
            {approveButton}
            {proofButton}
          </>
        ) : (
          <>
            {basePermissions?.decline && (
              <Button
                ref={decline}
                size={buttonSize}
                variant="secondary"
                onClick={() => {
                  setReturning(false);
                  setMode("decline");
                }}
              >
                {t("web.goals.changeCard.declineAction")}
              </Button>
            )}
            {approveButton}
            {proofButton}
          </>
        )
      }
    >
      {stale ? (
        <Notice tone="stale" role="status">
          {stale}
        </Notice>
      ) : (
        <div className={cardCss.change}>
          {revised && (
            <Notice tone="warning" role="status">
              {revised}
            </Notice>
          )}
          {change.currentDue !== shownDue && (
            <p className={cardCss.dates}>
              <span className={[cardCss.date, cardCss.dateBefore].join(" ")}>
                {format.monthDay(change.currentDue)}
              </span>
              <span className={cardCss.dateArrow} aria-hidden="true">
                →
              </span>
              <VisuallyHidden>
                {t("web.goals.changeCard.dateBecomes")}
              </VisuallyHidden>
              <span className={cardCss.date}>{format.monthDay(shownDue)}</span>
            </p>
          )}
          {change.currentWording !== shownWording && (
            <div className={cardCss.wording}>
              <p className={cardCss.wordingLine}>
                <PlainTextDiff
                  before={change.currentWording}
                  after={shownWording}
                  side="before"
                />
              </p>
              <p className={cardCss.wordingLine}>
                <PlainTextDiff
                  before={change.currentWording}
                  after={shownWording}
                  side="after"
                />
              </p>
            </div>
          )}
          {editing ? (
            <dl className={css.terms}>
              <div>
                <dt>{t("web.goals.changeCard.deadline")}</dt>
                <dd>
                  <Input
                    ref={deadlineRef}
                    type="date"
                    aria-label={t("web.goals.changeCard.newDeadline")}
                    value={due}
                    disabled={submitted}
                    onValueChange={(value) => {
                      resetPreview();
                      setDue(value);
                    }}
                  />
                </dd>
              </div>
              <div>
                <dt>{t("web.goals.changeCard.checkWording")}</dt>
                <dd>
                  <Textarea
                    aria-label={t("web.goals.changeCard.newWording")}
                    rows={2}
                    value={wording}
                    disabled={submitted}
                    onValueChange={(value) => {
                      resetPreview();
                      setWording(value);
                    }}
                  />
                </dd>
              </div>
            </dl>
          ) : (
            rationale && (
              <p className={cardCss.rationale}>
                <q dir="auto">{rationale}</q>
              </p>
            )
          )}
          {effectLines.length > 0 && (
            <div className={cardCss.effects}>
              {effectLines.map((line, index) => (
                <p key={index}>{line}</p>
              ))}
            </div>
          )}
          {review && (
            <div>
              <Button
                ref={previewButton}
                className={cardCss.previewToggle}
                size={buttonSize}
                variant="ghost"
                aria-expanded={preview}
                focusableWhenDisabled={loadingPreview}
                disabled={
                  loadingPreview ||
                  (editing &&
                    (submitted ||
                      (altered &&
                        !reviewedDraft &&
                        (!onPreview || !draft.due || !draft.wording))))
                }
                onClick={() => {
                  void showPreview();
                }}
              >
                <span className={cardCss.previewToggleContent}>
                  {preview
                    ? t("web.goals.changeCard.hidePreview")
                    : t("web.goals.changeCard.seeGoal")}
                  <Icon
                    icon={ChevronDown}
                    size="sm"
                    className={cardCss.chevron}
                    data-open={preview || undefined}
                  />
                </span>
              </Button>
              {preview && previewData && (
                <div className={cardCss.preview}>
                  <p className={cardCss.previewSummary}>
                    {previewData.health && (
                      <StatusLabel
                        object="goal"
                        state={goalHealth[previewData.health]}
                      />
                    )}
                    <span className={cardCss.previewReason}>
                      {previewData.reason}
                    </span>
                  </p>
                  <ul className={cardCss.pips} role="list">
                    {previewData.checks.map((check) => (
                      <li key={check.id ?? check.key}>
                        <CheckPip
                          state={checkStates[check.state]}
                          aria-hidden="true"
                        />{" "}
                        {check.key === change.checkId && change.checkTitle
                          ? change.checkTitle
                          : check.key}{" "}
                        <span className={cardCss.muted}>
                          {t("web.goals.changeCard.checkState", {
                            state: check.state,
                          })}
                        </span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </div>
          )}
          <OutcomeLine
            outcome={
              previewError
                ? {
                    kind: "failed",
                    message: t("web.goals.changeCard.previewFailed"),
                  }
                : undefined
            }
            onRetry={() => {
              previewButton.current?.focus({ preventScroll: true });
              void showPreview();
            }}
          />
          {readOnly && (
            <CapabilityLine cause="read-only">
              {t("web.goals.changeCard.readOnly")}
            </CapabilityLine>
          )}
        </div>
      )}
    </DecisionShell>
  );
}
