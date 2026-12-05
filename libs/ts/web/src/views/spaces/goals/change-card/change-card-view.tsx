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
import { dateLabel, elapsedDays } from "../goal-page/goal-model";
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

export interface ChangeCardViewProps extends SceneNavigation {
  goalKey: string;
  requestId: string;
  changeScope: { spaceId: string; goalKey: string; requestId: string };
  mayDecide: boolean;
  goal: string;
  context?: ReactNode;
  proposer: string;
  change: ProposedGoalChange;
  rationale: string;
  effect: string;
  stale?: string;
  revised?: string;
  chatHint?: string;
  phone: boolean;
  onClose: () => void;
  onApprove: (
    version: number,
    edits?: { due: string; wording: string },
  ) => void;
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
  const active =
    !props.stale &&
    props.mayDecide &&
    navigation.permissions?.has("write_content");
  const key = viewStateKey(
    sceneScopeKey(props, requestId),
    active,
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
  const [version, setVersion] = useState(change.version);
  const [due, setDue] = useState(change.due);
  const [wording, setWording] = useState(change.wording);
  const [preview, setPreview] = useState(false);
  const [returning, setReturning] = useState(false);
  const [origin] = useState(() =>
    typeof document !== "undefined" &&
    document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null,
  );
  const decline = useRef<HTMLButtonElement>(null);
  const submitted = useRef(false);
  if (version !== change.version) {
    setVersion(change.version);
    setDue(change.due);
    setWording(change.wording);
    setMode("read");
    setPreview(false);
    setReturning(false);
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
  const editing = mode === "edit";
  const dateChange = elapsedDays(change.currentDue, due);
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
              disabled={!wording.trim() || !due}
              onClick={() => {
                if (submitted.current) return;
                submitted.current = true;
                onApprove(
                  change.version,
                  editing ? { due, wording: wording.trim() } : undefined,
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
          <p>
            {proposer}’s rationale · <q>{rationale}</q>
          </p>
          <dl className={css.terms}>
            <div>
              <dt>
                Deadline
                {dateChange < 0 && " · Makes it harder"}
                {dateChange > 0 && " · Makes it easier"}
              </dt>
              <dd>
                {editing ? (
                  <Input
                    type="date"
                    aria-label="New deadline"
                    value={due}
                    onValueChange={setDue}
                  />
                ) : (
                  `${dateLabel(change.currentDue)} → ${dateLabel(due)}`
                )}
              </dd>
            </div>
            <div>
              <dt>{change.checkId} · reworded · Makes it easier</dt>
              <dd>
                {editing ? (
                  <Textarea
                    aria-label="New wording"
                    rows={2}
                    value={wording}
                    onValueChange={setWording}
                  />
                ) : (
                  <DiffView
                    title={change.checkTitle ?? change.currentWording}
                    path={goal}
                    changes={[
                      {
                        byline: proposer,
                        body: { before: change.currentWording, after: wording },
                      },
                    ]}
                    surface="embedded"
                    context="full"
                    header="legend"
                  />
                )}
              </dd>
            </div>
          </dl>
          <p>{effect}</p>
          <div>
            <Button
              size={buttonSize}
              variant="ghost"
              aria-expanded={preview}
              onClick={() => {
                setPreview(!preview);
              }}
            >
              {preview ? "Hide preview" : "Preview as approved"}
            </Button>
          </div>
          {preview && due && (
            <Notice>
              Due {dateLabel(due)}. <q>{wording}</q> will be unchecked.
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
