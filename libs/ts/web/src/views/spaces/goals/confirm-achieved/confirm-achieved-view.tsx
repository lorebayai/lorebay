"use client";

import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  viewStateKey,
  allowedRouteHref,
  sceneRouteHref,
  sceneScopeKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { isReleased } from "../../../../capabilities";
import {
  goalProofAccessKey,
  ProofCheck,
} from "../../requests/step-up/evidence";
import {
  claimedChecks,
  goalConfirmationKey,
  matchedClaimPasses,
} from "../../requests/step-up/model";
import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import { Cancel, DecisionShell } from "../decision-shell/decision-shell";
import css from "../decision-shell/decision-shell.module.css";
import { ReasonDecision } from "./reason-decision";

type GoalDecisionSubject = {
  spaceId: string;
  goalId: string;
  goalKey: string;
  revision: number;
} & ({ kind: "request"; requestId: string } | { kind: "goal" });

export type GoalDecisionOutcome =
  | { kind: "refused"; message: string }
  | { kind: "pending" | "unknown"; message?: string };

export type GoalDecisionResult = GoalDecisionOutcome | undefined;
type GoalDecisionTarget = { namespace: string; subject: GoalDecisionSubject };

export interface ConfirmAchievedViewProps extends SceneNavigation {
  goalKey: string;
  goalId: string;
  subject: GoalDecisionSubject;
  authority: { confirm: boolean; notYet: boolean };
  context: ReactNode;
  agent: string;
  preview: GoalConfirmation;
  review?: boolean;
  phone: boolean;
  focused?: boolean;
  focusedHref?: string;
  onClose: () => void;
  onConfirm: (
    decision: GoalDecisionTarget & {
      operation: "confirm_goal";
      passes: readonly string[];
    },
  ) => GoalDecisionResult | Promise<GoalDecisionResult>;
  onNotYet: (
    decision: GoalDecisionTarget & {
      operation: "not_yet_goal";
      reason: string;
    },
  ) => GoalDecisionResult | Promise<GoalDecisionResult>;
}

type SubmitDecision = (
  run: () => GoalDecisionResult | Promise<GoalDecisionResult>,
) => void;

export function useGoalDecisionSubmission(key: string) {
  const submitted = useRef(new Set<string>());
  const [outcomes, setOutcomes] = useState<
    ReadonlyMap<string, GoalDecisionOutcome>
  >(() => new Map());
  function setOutcome(outcome: GoalDecisionOutcome) {
    setOutcomes((current) => new Map(current).set(key, outcome));
  }
  const submit: SubmitDecision = (run) => {
    if (submitted.current.has(key)) return;
    submitted.current.add(key);
    setOutcome({ kind: "pending" });
    async function send() {
      try {
        const response = await run();
        if (response?.kind === "refused") submitted.current.delete(key);
        if (response) setOutcome(response);
      } catch {
        setOutcome({
          kind: "unknown",
          message: "The decision outcome is unknown.",
        });
      }
    }
    void send();
  };
  const outcome = outcomes.get(key);
  return { outcome, pending: !!outcome && outcome.kind !== "refused", submit };
}

export function GoalDecisionNotice({
  outcome,
}: {
  outcome?: GoalDecisionOutcome;
}) {
  return outcome?.message ? (
    <Notice
      tone={outcome.kind === "refused" ? "danger" : "warning"}
      role={outcome.kind === "refused" ? "alert" : "status"}
    >
      {outcome.message}
    </Notice>
  ) : null;
}

export function ConfirmAchievedView(props: ConfirmAchievedViewProps) {
  const frameBase = useContext(FrameWebBase);
  const base = props.webBase ?? frameBase;
  const { subject, goalKey, goalId, spaceId, navigation, focused, preview } =
    props;
  const requests = isReleased("achievement_requests", navigation.released);
  const requestId = subject.kind === "request" ? subject.requestId : undefined;
  const decisionKey = viewStateKey(
    sceneScopeKey(props, goalId),
    "goal-confirmation",
    subject.kind,
    requestId,
    subject.revision,
  );
  const submission = useGoalDecisionSubmission(decisionKey);
  const focusedHref =
    focused &&
    allowedRouteHref(
      base,
      navigation,
      props.focusedHref,
      requests
        ? ["request_link", "step_up_link"]
        : ["goal_link", "step_up_link"],
      { spaceId },
    );
  if (
    !sceneRouteHref(base, props, "goal", goalKey) ||
    !goalId ||
    subject.spaceId !== spaceId ||
    subject.goalId !== goalId ||
    subject.goalKey !== goalKey ||
    (requests ? !requestId : subject.kind !== "goal") ||
    (focused &&
      (!focusedHref ||
        (!requests && !isReleased("step_up", navigation.released))))
  )
    return null;
  const writable = !!navigation.permissions?.has("write_content");
  const authority = {
    confirm:
      writable &&
      props.authority.confirm &&
      (requests || focused || claimedChecks(preview).length === 0),
    notYet: writable && props.authority.notYet,
  };
  return (
    <ScopedConfirmation
      key={viewStateKey(
        decisionKey,
        goalConfirmationKey(preview),
        goalProofAccessKey(base, navigation, spaceId, preview),
        authority.confirm,
        authority.notYet,
      )}
      {...props}
      {...submission}
      webBase={base}
      authority={authority}
    />
  );
}

function ScopedConfirmation({
  context,
  agent,
  preview,
  subject,
  namespace,
  authority,
  spaceId,
  navigation,
  webBase = "",
  review,
  phone,
  focused,
  onClose,
  onConfirm,
  onNotYet,
  outcome,
  pending,
  submit,
}: ConfirmAchievedViewProps & ReturnType<typeof useGoalDecisionSubmission>) {
  const [picked, setPicked] = useState<ReadonlySet<string>>(() => new Set());
  const [deferring, setDeferring] = useState(false);
  const [returning, setReturning] = useState(false);
  const [origin] = useState(() =>
    typeof document !== "undefined" &&
    document.activeElement instanceof HTMLElement
      ? document.activeElement
      : null,
  );
  const notYet = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (focused && returning && !deferring)
      notYet.current?.focus({ preventScroll: true });
  }, [deferring, focused, returning]);
  const claims = claimedChecks(preview);
  const passes = matchedClaimPasses(preview, picked);
  const remaining = claims.length - passes.length;
  const exact = subject.revision === preview.revision;
  const mayConfirm = authority.confirm && exact;
  const mayDefer = authority.notYet && exact;
  const eligible =
    mayConfirm &&
    !pending &&
    (claims.length === 0 || (review && remaining === 0));
  const notice = <GoalDecisionNotice outcome={outcome} />;
  if (deferring && mayDefer)
    return (
      <ReasonDecision
        title="Not yet"
        label="What remains?"
        submit="Keep goal open"
        hint={`Your reason goes to ${agent} at its next call.`}
        context={context}
        phone={phone}
        focused={focused}
        onClose={onClose}
        onCancel={() => {
          setReturning(true);
          setDeferring(false);
        }}
        disabled={pending}
        onSend={(reason) => {
          if (!pending)
            submit(() =>
              onNotYet({
                operation: "not_yet_goal",
                namespace,
                subject: { ...subject },
                reason,
              }),
            );
        }}
      >
        {notice}
      </ReasonDecision>
    );
  return (
    <DecisionShell
      title={review ? "Review checks & confirm" : "Confirm achieved"}
      context={context}
      phone={phone}
      focused={focused}
      onClose={onClose}
      initialFocus={returning ? () => notYet.current : undefined}
      returnFocus={origin}
      actions={
        <>
          <Button
            variant="primary"
            size={phone ? "touch" : "lg"}
            disabled={!eligible}
            onClick={() => {
              if (eligible)
                submit(() =>
                  onConfirm({
                    operation: "confirm_goal",
                    namespace,
                    subject: { ...subject },
                    passes,
                  }),
                );
            }}
          >
            Confirm achieved
          </Button>
          {review && remaining > 0 && (
            <span role="status" className={css.footNote}>
              {remaining} to check
            </span>
          )}
          {mayDefer && (
            <Button
              ref={notYet}
              disabled={pending}
              size={phone ? "touch" : "lg"}
              onClick={() => {
                setReturning(false);
                setDeferring(true);
              }}
            >
              Not yet…
            </Button>
          )}
          <Cancel phone={phone} onClick={onClose} />
        </>
      }
    >
      {notice}
      {!exact && (
        <Notice tone="stale">
          The goal changed. Read the current checks before deciding.
        </Notice>
      )}
      <ul className={css.list} aria-label="Goal checks">
        {preview.checks.map((check) => (
          <ProofCheck
            key={check.key}
            check={check}
            base={webBase}
            navigation={navigation}
            spaceId={spaceId}
            checked={picked.has(check.key)}
            mayCheck={Boolean(review && mayConfirm)}
            disabled={pending || !mayConfirm}
            onCheck={(pass) => {
              setPicked((current) => {
                const next = new Set(current);
                if (pass) next.add(check.key);
                else next.delete(check.key);
                return next;
              });
            }}
          />
        ))}
      </ul>
      {preview.effects.map((effect, index) => (
        <p key={index}>{effect}</p>
      ))}
      {!!preview.spend.length && (
        <section aria-label="Reported spend">
          {preview.spend.map((line, index) => (
            <p key={index}>{line}</p>
          ))}
        </section>
      )}
    </DecisionShell>
  );
}

export function ConfirmAchievedShortLink(
  props: Omit<ConfirmAchievedViewProps, "focused">,
) {
  return <ConfirmAchievedView {...props} focused />;
}
