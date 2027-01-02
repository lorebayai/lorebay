"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import {
  CheckPip,
  CheckPipsBar,
  type CheckPipState,
} from "@lorebay/ui/check-pips";
import { diffLines } from "@lorebay/ui/diff-view";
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
import { goalDate } from "../goal-page/goal-model";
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
type GoalHealthKey = keyof typeof goalHealth;
type Edits = { due: string; wording: string };
type ReviewedEdits = {
  basedOnVersion: number;
  edits: Edits;
  review: GoalChangeReview;
  authority?: BoundRequestAuthority;
  handoffHref?: string;
};

const minSharedRatio = 0.2;

function countNonSpace(text: string): number {
  let count = 0;
  for (const ch of text) {
    if (!/\s/u.test(ch)) count++;
  }
  return count;
}

function splitOuterSpace(text: string): [string, string, string] {
  const lead = /^\s*/u.exec(text)?.[0] ?? "";
  const trail = /\s*$/u.exec(text)?.[0] ?? "";
  const start = lead.length;
  const end = text.length - trail.length;
  if (start >= end) return [text, "", ""];
  return [lead, text.slice(start, end), trail];
}

function renderWordingDiff(before: string, after: string): ReactNode {
  const lines = diffLines(before, after);
  let sameChars = 0;
  let beforeChars = 0;
  let afterChars = 0;
  for (const line of lines) {
    if (line.kind === "changed") {
      for (const span of line.spans) {
        if ("same" in span) {
          const n = countNonSpace(span.same);
          sameChars += n;
          beforeChars += n;
          afterChars += n;
        } else {
          beforeChars += countNonSpace(span.removed);
          afterChars += countNonSpace(span.added);
        }
      }
    } else if (line.kind === "unchanged") {
      const n = countNonSpace(line.text);
      sameChars += n;
      beforeChars += n;
      afterChars += n;
    } else if (line.kind === "removed") {
      beforeChars += countNonSpace(line.text);
    } else {
      afterChars += countNonSpace(line.text);
    }
  }
  const sharedRatio = sameChars / Math.max(beforeChars, afterChars, 1);
  if (sharedRatio < minSharedRatio) {
    return (
      <div className={cardCss.wording}>
        <p className={cardCss.wordingOld}>{before}</p>
        <p className={cardCss.wordingNew}>{after}</p>
      </div>
    );
  }
  const oldParts: ReactNode[] = [];
  const newParts: ReactNode[] = [];
  lines.forEach((line, lineIndex) => {
    const onOld = line.kind !== "added";
    const onNew = line.kind !== "removed";
    if (onOld && oldParts.length > 0) oldParts.push("\n");
    if (onNew && newParts.length > 0) newParts.push("\n");
    if (line.kind === "changed") {
      line.spans.forEach((span, spanIndex) => {
        const key = `${String(lineIndex)}-${String(spanIndex)}`;
        if ("same" in span) {
          oldParts.push(span.same);
          newParts.push(span.same);
        } else {
          if (span.removed) {
            const [lead, core, trail] = splitOuterSpace(span.removed);
            oldParts.push(
              lead,
              core ? (
                <del key={`r-${key}`} className={cardCss.removedWord}>
                  {core}
                </del>
              ) : null,
              trail,
            );
          }
          if (span.added) {
            const [lead, core, trail] = splitOuterSpace(span.added);
            newParts.push(
              lead,
              core ? (
                <ins key={`a-${key}`} className={cardCss.addedWord}>
                  {core}
                </ins>
              ) : null,
              trail,
            );
          }
        }
      });
    } else if (line.kind === "unchanged") {
      oldParts.push(line.text);
      newParts.push(line.text);
    } else if (line.kind === "removed") {
      const [lead, core, trail] = splitOuterSpace(line.text);
      oldParts.push(
        lead,
        core ? (
          <del key={`r-${String(lineIndex)}`} className={cardCss.removedWord}>
            {core}
          </del>
        ) : null,
        trail,
      );
    } else {
      const [lead, core, trail] = splitOuterSpace(line.text);
      newParts.push(
        lead,
        core ? (
          <ins key={`a-${String(lineIndex)}`} className={cardCss.addedWord}>
            {core}
          </ins>
        ) : null,
        trail,
      );
    }
  });
  return (
    <div className={cardCss.wording}>
      <p className={cardCss.wordingOld}>{oldParts}</p>
      <p className={cardCss.wordingNew}>{newParts}</p>
    </div>
  );
}

function formatDeadline(
  format: ReturnType<typeof useFormats>,
  day: string,
  beside: string,
  referenceTime: number,
) {
  const thisYear = String(new Date(referenceTime).getUTCFullYear());
  const sameCurrentYear =
    day.startsWith(thisYear) && beside.startsWith(thisYear);
  return format.dateTime(day, {
    month: "short",
    day: "numeric",
    year: sameCurrentYear ? undefined : "numeric",
    timeZone: "UTC",
  });
}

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
  currentHealth?: GoalHealthKey | null;
  checkTitles?: Readonly<Record<string, string>>;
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
  currentHealth,
  checkTitles,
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
  const [referenceTime] = useState(() => Date.now());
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
  const currentDay = goalDate(change.currentDue, referenceTime);
  const shownDay = goalDate(shownDue, referenceTime);
  const thisYear = String(new Date(referenceTime).getUTCFullYear());
  const showYear = Boolean(
    currentDay &&
    shownDay &&
    !(currentDay.startsWith(thisYear) && shownDay.startsWith(thisYear)),
  );
  const beforeHealth = currentHealth ?? null;
  const afterHealth = previewData?.health ?? null;
  const canPreview = Boolean(previewData || (editing && altered && onPreview));
  const checkRows = previewData
    ? previewData.checks.map((check) => ({
        key: check.id ?? check.key,
        state: checkStates[check.state],
        rawState: check.state,
        title:
          checkTitles?.[check.key] ??
          (check.key === change.checkId ? change.checkTitle : undefined),
      }))
    : [];
  const allChecksTitled = checkRows.every((row) => Boolean(row.title));
  const passedChecks = checkRows.filter((row) => row.state === "passed").length;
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
          {currentDay && shownDay && currentDay !== shownDay && (
            <div
              className={cardCss.dates}
              data-with-year={showYear || undefined}
            >
              <div className={cardCss.dateColumn}>
                <span className={[cardCss.date, cardCss.dateBefore].join(" ")}>
                  {formatDeadline(format, currentDay, shownDay, referenceTime)}
                </span>
                {beforeHealth && (
                  <span className={cardCss.dateState}>
                    {t("web.goals.changeCard.healthState", {
                      state: beforeHealth,
                    })}
                  </span>
                )}
              </div>
              <div className={cardCss.dateTarget}>
                <span className={cardCss.dateArrow} aria-hidden="true">
                  →
                </span>
                <VisuallyHidden>
                  {t("web.goals.changeCard.dateBecomes")}
                </VisuallyHidden>
                <div className={cardCss.dateColumn}>
                  <span className={cardCss.date}>
                    {formatDeadline(
                      format,
                      shownDay,
                      currentDay,
                      referenceTime,
                    )}
                  </span>
                  {afterHealth && (
                    <span className={cardCss.dateState}>
                      {t(
                        beforeHealth === afterHealth
                          ? "web.goals.changeCard.healthStillState"
                          : "web.goals.changeCard.healthState",
                        { state: afterHealth },
                      )}
                    </span>
                  )}
                </div>
              </div>
            </div>
          )}
          {change.currentWording !== shownWording &&
            renderWordingDiff(change.currentWording, shownWording)}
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
          {canPreview && (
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
                  <span
                    className={cardCss.chevron}
                    data-open={preview || undefined}
                    aria-hidden="true"
                  >
                    <Icon icon={ChevronDown} size="sm" />
                  </span>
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
                  {checkRows.length > 0 &&
                    (allChecksTitled ? (
                      <ul className={cardCss.pips} role="list">
                        {checkRows.map((check) => (
                          <li key={check.key}>
                            <CheckPip state={check.state} aria-hidden="true" />{" "}
                            {check.title}{" "}
                            <span className={cardCss.muted}>
                              {t("web.goals.changeCard.checkState", {
                                state: check.rawState,
                              })}
                            </span>
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <div className={cardCss.pipsBar}>
                        <CheckPipsBar
                          states={checkRows.map((check) => check.state)}
                        />
                        <span className={cardCss.muted}>
                          {t("web.goals.changeCard.checksSummary", {
                            passed: passedChecks,
                            total: checkRows.length,
                          })}
                        </span>
                      </div>
                    ))}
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
