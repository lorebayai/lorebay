"use client";

import { Button } from "@lorebay/ui/button";
import { DiffView } from "@lorebay/ui/diff-view";
import { Input } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { Textarea } from "@lorebay/ui/textarea";
import { useContext, useRef, useState, type ReactNode } from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  viewStateKey,
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { ReasonDecision } from "../confirm-achieved/reason-decision";
import { Cancel, DecisionShell } from "../decision-shell/decision-shell";
import type { DecisionReview } from "../../../../api/decision-review";
import { goalChangeKey } from "../../requests/step-up/model";
import { GoalProposal } from "../../requests/waiting-on-you/review-evidence";
import { dateLabel } from "../goal-page/goal-model";
import css from "../decision-shell/decision-shell.module.css";

export interface ProposedGoalChange {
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
};

export interface ChangeCardViewProps extends SceneNavigation {
  goalKey: string;
  requestId: string;
  changeScope: {
    spaceId: string;
    goalKey: string;
    requestId: string;
    proposalId?: string;
  };
  mayDecide: boolean;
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

export function ChangeCardView(props: ChangeCardViewProps) {
  const frameBase = useContext(FrameWebBase);
  const { change, changeScope, spaceId, requestId, goalKey, navigation } =
    props;
  if (
    !sceneRouteHref(props.webBase ?? frameBase, props, "goal", goalKey) ||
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
  const key = viewStateKey(
    sceneScopeKey(props, requestId),
    active,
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
      stale={active ? undefined : props.stale}
      readOnly={!active}
    />
  );
}

function ScopedChangeCard({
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
  readOnly,
}: ChangeCardViewProps & { readOnly: boolean }) {
  const [mode, setMode] = useState<"read" | "edit" | "decline">("read");
  const [due, setDue] = useState(change.due);
  const [wording, setWording] = useState(change.wording);
  const [preview, setPreview] = useState(false);
  const [reviewed, setReviewed] = useState<ReviewedEdits>();
  const [previewError, setPreviewError] = useState(false);
  const [loadingPreview, setLoadingPreview] = useState(false);
  const previewRequest = useRef(0);
  const [returning, setReturning] = useState(false);
  const [origin] = useState(() =>
    typeof document !== "undefined" &&
    document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null,
  );
  const decline = useRef<HTMLButtonElement>(null);
  const submitted = useRef(false);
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
      ? reviewed.review
      : undefined;
  const decisionReview = editing && altered ? reviewedDraft : review;
  function resetPreview() {
    previewRequest.current += 1;
    setReviewed(undefined);
    setPreviewError(false);
    setLoadingPreview(false);
    setPreview(false);
  }
  async function showPreview() {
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
  if (!readOnly && mode === "decline")
    return (
      <ReasonDecision
        title="Decline the change"
        context={goal}
        label="Why decline?"
        submit="Decline change"
        hint={`Your reply goes back to ${proposer}.`}
        phone={phone}
        optional
        onClose={onClose}
        onCancel={() => {
          setReturning(true);
          setMode("read");
        }}
        onSend={(reason) => {
          if (submitted.current) return;
          submitted.current = true;
          onDecline(change.version, reason);
        }}
      />
    );
  return (
    <DecisionShell
      title="Change to this goal"
      context={context}
      phone={phone}
      onClose={onClose}
      initialFocus={returning ? () => decline.current : undefined}
      returnFocus={origin}
      actionHint={!stale && !editing ? chatHint : undefined}
      actions={
        readOnly ? (
          <Button size={buttonSize} onClick={onClose}>
            Close
          </Button>
        ) : (
          <>
            <Button
              size={buttonSize}
              variant="primary"
              disabled={
                !decisionReview || (editing && (!draft.wording || !draft.due))
              }
              onClick={() => {
                if (submitted.current || !decisionReview) return;
                submitted.current = true;
                onApprove(
                  decisionReview.change.version,
                  editing && altered ? draft : undefined,
                );
              }}
            >
              {editing
                ? "Approve with your edits"
                : `Approve version ${String(change.version)}`}
            </Button>
            {!phone && !editing && (
              <Button
                size={buttonSize}
                onClick={() => {
                  resetPreview();
                  setMode("edit");
                }}
              >
                Edit, then approve
              </Button>
            )}
            {!editing && (
              <Button
                ref={decline}
                size={buttonSize}
                onClick={() => {
                  setReturning(false);
                  setMode("decline");
                }}
              >
                Decline…
              </Button>
            )}
            <Cancel
              phone={phone}
              onClick={
                editing
                  ? () => {
                      resetPreview();
                      setMode("read");
                      setDue(change.due);
                      setWording(change.wording);
                    }
                  : onClose
              }
            />
          </>
        )
      }
    >
      {stale ? (
        <Notice tone="stale" role="status">
          {stale}
        </Notice>
      ) : (
        <>
          {revised && (
            <Notice tone="warning" role="status">
              {revised}
            </Notice>
          )}
          {decisionReview && (
            <GoalProposal
              review={decisionReview}
              previewPips
              showPreview={preview}
            />
          )}
          {editing ? (
            <dl className={css.terms}>
              <div>
                <dt>Deadline</dt>
                <dd>
                  <Input
                    type="date"
                    aria-label="New deadline"
                    value={due}
                    onValueChange={(value) => {
                      resetPreview();
                      setDue(value);
                    }}
                  />
                </dd>
              </div>
              <div>
                <dt>{change.checkId}</dt>
                <dd>
                  <Textarea
                    aria-label="New wording"
                    rows={2}
                    value={wording}
                    onValueChange={(value) => {
                      resetPreview();
                      setWording(value);
                    }}
                  />
                </dd>
              </div>
            </dl>
          ) : !review ? (
            <>
              <p>
                {proposer}’s rationale · <q>{rationale}</q>
              </p>
              <p>
                Deadline · {dateLabel(change.currentDue)} →{" "}
                {dateLabel(change.due)}
              </p>
              <DiffView
                title={change.checkTitle ?? change.currentWording}
                path={goal}
                changes={[
                  {
                    byline: proposer,
                    body: {
                      before: change.currentWording,
                      after: change.wording,
                    },
                  },
                ]}
                surface="embedded"
                context="full"
                header="legend"
              />
              <p>{effect}</p>
            </>
          ) : null}
          {review && (
            <div>
              <Button
                size={buttonSize}
                variant="ghost"
                aria-expanded={preview}
                disabled={
                  loadingPreview ||
                  (editing &&
                    altered &&
                    !reviewedDraft &&
                    (!onPreview || !draft.due || !draft.wording))
                }
                onClick={() => {
                  void showPreview();
                }}
              >
                {preview ? "Hide preview" : "Preview as approved"}
              </Button>
            </div>
          )}
          {previewError && (
            <Notice tone="danger" role="alert">
              Couldn’t load the preview. Try again.
            </Notice>
          )}
          {phone && <p>Edit on a computer</p>}
          {readOnly ? (
            <p>This request is read-only.</p>
          ) : (
            <p>Nothing changes until you decide.</p>
          )}
        </>
      )}
    </DecisionShell>
  );
}
