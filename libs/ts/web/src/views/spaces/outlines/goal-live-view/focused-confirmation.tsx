"use client";

import { confirmationWords } from "./confirmation-words";
import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { FocusedPage } from "@lorebay/ui/focused-page";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { Logo } from "@lorebay/ui/logo";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import type { RoadActor } from "@lorebay/ui/goal-live-road";
import { ArrowLeft } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { OfflineNotice } from "../../../../shell/state-view";
import {
  viewStateKey,
  followRouteLink,
} from "../../../../shell/route-navigation";
import type { useGoalDecisionSubmission } from "../../goals/confirm-achieved/confirm-achieved-view";
import { ProofCheck } from "../../requests/step-up/evidence";
import { ReasonForm } from "../../requests/waiting-on-you/decision-reason";
import {
  claimedChecks,
  goalProofKey,
  matchedClaimPasses,
  stepUpChannel,
  type StepUpRequest,
  type StepUpState,
} from "../../requests/step-up/model";
import {
  StepUpView,
  useStepUpScope,
  type StepUpViewProps,
} from "../../requests/step-up/step-up-view";
import { PersonLine } from "./request-panel";
import styles from "./layout.module.css";
import stepUpStyles from "../../requests/step-up/step-up.module.css";
import panel from "./panel-content.module.css";

const tints = { "tint-1": 1, "tint-2": 2, "tint-3": 3 } as const;

function actorOf(actor: StepUpRequest["asker"]): RoadActor {
  if ("initials" in actor)
    return { name: actor.name, initials: actor.initials };
  const tone = actor.tone;
  return {
    name: actor.name,
    harness: actor.harness,
    tint: tone && tone in tints ? tints[tone] : 1,
  };
}

type FocusedProps = Omit<StepUpViewProps, "view"> & {
  view: Extract<StepUpState, { state: "pending" | "decided" }>;
  submission: ReturnType<typeof useGoalDecisionSubmission>;
};

export function FocusedConfirmation({ submission, ...props }: FocusedProps) {
  const scope = useStepUpScope(props);
  const subject = props.view.request.subject;
  const binding = viewStateKey(
    props.namespace,
    props.spaceId,
    props.requestId,
    props.targetId,
    subject.kind === "goal" ? goalProofKey(subject) : undefined,
  );
  const { spaceId } = scope;
  if (!scope.canRead || !spaceId || subject.kind !== "goal")
    return <StepUpView {...props} />;
  return (
    <ScopedConfirmation
      key={viewStateKey(binding, scope.canDecide, scope.proofAccessKey)}
      {...props}
      scope={scope}
      spaceId={spaceId}
      submission={submission}
    />
  );
}

function ScopedConfirmation({
  view,
  scope,
  submission,
  ...props
}: FocusedProps & {
  scope: ReturnType<typeof useStepUpScope>;
  spaceId: string;
}) {
  const t = useTranslations();
  const { request } = view;
  const { subject } = request;
  const {
    online,
    onRecovery,
    onDecide,
    onGoalDecision,
    onBack,
    phone = false,
    initialForm,
  } = props;
  const { canDecide } = scope;
  const [reason, setReason] = useState(() =>
    initialForm ? { focusOnOpen: false } : undefined,
  );
  const [passes, setPasses] = useState<ReadonlySet<string>>(() => new Set());
  const [submissionAttempt, setSubmissionAttempt] = useState(0);
  const heading = useRef<HTMLHeadingElement>(null);
  const decline = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    heading.current?.focus({ preventScroll: true });
  }, []);

  if (view.state === "decided" || subject.kind !== "goal")
    return (
      <StepUpView
        {...props}
        view={view}
        focusReceipt={submission.pending || props.focusReceipt}
      />
    );

  const { preview } = subject;
  const required = claimedChecks(preview);
  const checked = matchedClaimPasses(preview, passes);
  const left = required.length - checked.length;
  const disabled = !online || submission.pending;
  const density = phone && required.length ? undefined : "compact";
  const asker = actorOf(request.asker);
  function submit(action: "confirm" | "declined", words?: string) {
    if (!canDecide || disabled || (action === "confirm" && left > 0)) return;
    submission.submit(() => {
      setSubmissionAttempt((attempt) => attempt + 1);
      const intent = {
        requestId: request.id,
        goalBinding: request.goalBinding,
        action,
        operation: action === "confirm" ? "confirm_goal" : "not_yet_goal",
        version: preview.revision,
        channel: stepUpChannel(t, request.openedFrom),
        ...(action === "confirm" ? { passes: checked } : {}),
        reason: words || undefined,
      } as const;
      if (onGoalDecision) return onGoalDecision(intent);
      onDecide(intent);
    });
  }

  return (
    <FocusedPage
      appearance="record"
      titleSize="section"
      brand={
        <div className={styles.confirmationBrand}>
          <Logo />
          {scope.targetHref && (
            <div className={styles.confirmationReturn}>
              <Link
                href={scope.targetHref}
                onClick={(event) => {
                  if (scope.targetHref)
                    followRouteLink(event, scope.targetHref, onBack);
                }}
              >
                <span className={styles.confirmationReturnLabel}>
                  <Icon icon={ArrowLeft} size="sm" />{" "}
                  {t("web.goalOutlines.request.backToGoal")}
                </span>
              </Link>
            </div>
          )}
        </div>
      }
      title={
        <h1 ref={heading} tabIndex={-1}>
          {t("web.goalOutlines.request.confirmation")}
        </h1>
      }
      trust={
        <PersonLine
          name={asker.name}
          actor={asker}
          words={(person) =>
            t.rich("web.goalOutlines.request.reportsDone", {
              person: () => person,
              timed: request.age ? "yes" : "no",
              age: request.age ?? "",
            })
          }
        />
      }
      actionLayout="stack"
      primaryAction={
        canDecide && (
          <div className={styles.confirmationActions}>
            {reason ? (
              <ReasonForm
                form={{
                  ...confirmationWords(t, asker.name).reason,
                  cancelLabel: t("web.goalOutlines.request.back"),
                }}
                phone={phone}
                actionSize="page-action"
                actionDensity={density}
                stacked={phone}
                focused={{ disabled, focusOnOpen: reason.focusOnOpen }}
                send={(words) => {
                  submit("declined", words);
                }}
                cancel={() => {
                  setReason(undefined);
                  requestAnimationFrame(() => decline.current?.focus());
                }}
              />
            ) : (
              <div
                className={styles.confirmationVerdicts}
                data-phone={phone || undefined}
              >
                {left > 0 && (
                  <p className={panel.context} role="status">
                    {t("web.goalOutlines.request.leftToCheck", { count: left })}
                  </p>
                )}
                <Button
                  variant="primary"
                  size="page-action"
                  density={density}
                  disabled={disabled || left > 0}
                  data-testid="goal-confirm-achieved"
                  onClick={() => {
                    submit("confirm");
                  }}
                >
                  {t("web.goalOutlines.request.confirmAchieved")}
                </Button>
                <Button
                  ref={decline}
                  size="page-action"
                  density={density}
                  disabled={disabled}
                  onClick={() => {
                    setReason({ focusOnOpen: true });
                  }}
                >
                  {t("web.goalOutlines.request.notYet")}
                </Button>
              </div>
            )}
          </div>
        )
      }
    >
      <div className={styles.confirmationBody}>
        <OutcomeLine key={submissionAttempt} outcome={submission.outcome} />
        {!online && canDecide && (
          <OfflineNotice onRetry={onRecovery}>
            {t("web.goalOutlines.request.offline")}
          </OfflineNotice>
        )}
        {request.claim && (
          <blockquote>
            <q>{request.claim}</q>
          </blockquote>
        )}
        <section aria-label={request.target.title}>
          <ul
            aria-label={t("web.goalOutlines.request.checks")}
            className={stepUpStyles.checks}
          >
            {preview.checks.map((check) => (
              <ProofCheck
                key={check.key}
                check={check}
                words={{
                  passed: t("web.goalOutlines.request.proofPassed"),
                  claimed: t("web.goalOutlines.request.proofClaimed"),
                  missing: t("web.goalOutlines.request.proofMissing"),
                  pass: t("web.goalOutlines.request.passThisCheck"),
                }}
                base={scope.base}
                navigation={props.navigation}
                spaceId={props.spaceId}
                checked={passes.has(check.key)}
                mayCheck={canDecide}
                disabled={disabled}
                onCheck={(pass) => {
                  setPasses((current) => {
                    const next = new Set(current);
                    if (pass) next.add(check.key);
                    else next.delete(check.key);
                    return next;
                  });
                }}
              />
            ))}
          </ul>
          {(preview.effects.length > 0 || preview.spend.length > 0) && (
            <div className={styles.confirmationEffects}>
              {preview.effects.map((effect, index) => (
                <p key={index}>{effect}</p>
              ))}
              {!!preview.spend.length && (
                <section
                  aria-label={t("web.goalOutlines.request.reportedSpend")}
                >
                  {preview.spend.map((line, index) => (
                    <p key={index}>{line}</p>
                  ))}
                </section>
              )}
            </div>
          )}
        </section>
        {!canDecide && (
          <CapabilityLine
            cause="read-only"
            className={styles.confirmationRestriction}
          >
            {t("web.goalOutlines.request.readOnly")}
          </CapabilityLine>
        )}
      </div>
    </FocusedPage>
  );
}
