"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { Notice } from "@lorebay/ui/notice";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import { ReasonForm } from "../waiting-on-you/decision-reason";
import { initials } from "../../../people/members/model";
import { ProofCheck } from "./evidence";
import { claimedChecks, matchedClaimPasses } from "./model";
import type {
  GoalStepUpModel,
  RuleStepUpCardState,
  RuleStepUpSignInNotice,
} from "./rule-step-up-model";
import { Receipt } from "./step-up-view";
import {
  StepUpShell,
  StepUpRefusal,
  StepUpPassword,
  useStepUpCardFocus,
} from "./step-up-shell";
import css from "./step-up.module.css";
import cardCss from "./rule-step-up.module.css";
import goalCss from "./goal-step-up.module.css";

export function GoalStepUpView({
  model,
  webBase,
  phone,
  online,
  refreshFailed,
  signInNotice,
  navigation,
  card,
  passes,
  onPasses,
  onConfirm,
  onNotYet,
  onMode,
  onPassword,
  onClearError,
  onRetryOnline,
  onReload,
}: {
  model: GoalStepUpModel;
  webBase: string;
  phone: boolean;
  online: boolean;
  refreshFailed?: boolean;
  signInNotice?: RuleStepUpSignInNotice;
  navigation: RouteNavigation;
  card: RuleStepUpCardState;
  passes: ReadonlySet<string>;
  onPasses: (key: string, checked: boolean) => void;
  onConfirm: () => void;
  onNotYet: (reason: string) => void;
  onMode: (mode: RuleStepUpCardState["mode"]) => void;
  onPassword: (value: string) => void;
  onClearError: () => void;
  onRetryOnline?: () => void;
  onReload?: () => void;
}) {
  const t = useTranslations();
  const pending = model.status === "pending";
  const { bindCard, pendingFocusRef } = useStepUpCardFocus(
    [{ id: model.requestId, kind: pending ? "open" : "decided" }],
    { [model.requestId]: card },
  );
  const preview = model.preview;
  const left = preview
    ? claimedChecks(preview).length - matchedClaimPasses(preview, passes).length
    : 0;
  const disabled = !online || card.pending;
  const size = phone ? "touch" : "lg";
  const resolution = model.resolution;
  const move = (target: "confirm" | "decline" | "continue" | "settled") => {
    pendingFocusRef.current = { changeId: model.requestId, target };
  };
  return (
    <StepUpShell
      model={model}
      kind="goal"
      title={t("web.goalStepUp.goalTitle", { goal: model.target.title })}
      phone={phone}
      online={online}
      allDecided={!pending}
      refreshFailed={refreshFailed}
      signInNotice={signInNotice}
      navigation={navigation}
      onRetryOnline={onRetryOnline}
    >
      {(model.status !== "withdrawn" || card.refusal) && (
        <Card ref={bindCard(model.requestId)} className={cardCss.card}>
          {preview && (
            <>
              <ul className={css.checks}>
                {preview.checks.map((check) => (
                  <ProofCheck
                    key={check.key}
                    check={check}
                    checked={passes.has(check.key)}
                    mayCheck={pending && card.mode !== "declining"}
                    disabled={disabled || card.needsPassword}
                    onCheck={(checked) => {
                      onPasses(check.key, checked);
                    }}
                    base={webBase}
                    navigation={navigation}
                    spaceId={model.spaceId}
                    words={{
                      passed: t("web.goalStepUp.passed"),
                      claimed: t("web.goalStepUp.claimed"),
                      missing: t("web.goalStepUp.missingEvidence"),
                      pass: t("web.goalStepUp.pass"),
                    }}
                  />
                ))}
              </ul>
              <ul className={css.effects}>
                {preview.effects.map((effect) => (
                  <li key={effect}>{effect}</li>
                ))}
              </ul>
              {preview.spend.length > 0 && (
                <ul className={css.effects}>
                  {preview.spend.map((spend) => (
                    <li key={spend}>{spend}</li>
                  ))}
                </ul>
              )}
            </>
          )}
          <StepUpRefusal refusal={card.refusal} onReload={onReload} />
          {!pending ? (
            resolution ? (
              <Receipt
                live
                tone={
                  resolution.decision === "confirm_goal" ? "success" : "info"
                }
                receipt={{
                  title: t(
                    resolution.decision === "confirm_goal"
                      ? "web.goalStepUp.goalConfirmed"
                      : "web.goalStepUp.goalNotYet",
                  ),
                  actor: resolution.by
                    ? {
                        name: resolution.by.name,
                        initials: initials(resolution.by.name),
                      }
                    : undefined,
                  channel: resolution.channel,
                  time: model.time,
                  dateTime: model.decidedAt ?? undefined,
                  detail:
                    resolution.decision === "not_yet_goal"
                      ? resolution.outcome
                      : undefined,
                }}
                words={{ by: (name) => t("web.stepUp.by", { name }) }}
              />
            ) : model.status === "withdrawn" ? null : (
              <Notice tone="stale" title={t("web.stepUp.decidedStale")} />
            )
          ) : refreshFailed ? null : card.mode === "declining" ? (
            <ReasonForm
              form={{
                label: t("web.goalStepUp.whatRemains"),
                variant: "required",
                options: [],
                submit: t("web.goalStepUp.keepGoalOpen"),
                cancelLabel: t("web.stepUp.back"),
              }}
              phone={phone}
              stacked
              actionSize={size}
              focused={{ disabled, focusOnOpen: true }}
              disabled={disabled}
              error={card.declineError}
              onClearError={onClearError}
              send={(reason) => {
                move("settled");
                onNotYet(reason);
              }}
              cancel={() => {
                move("decline");
                onMode("idle");
              }}
            />
          ) : (
            <form
              className={cardCss.confirmForm}
              onSubmit={(event) => {
                event.preventDefault();
                if (disabled || left > 0) return;
                move("settled");
                onConfirm();
              }}
            >
              {card.needsPassword && (
                <StepUpPassword value={card.password} onChange={onPassword} />
              )}
              <div className={goalCss.actions}>
                <div className={goalCss.confirm}>
                  <Button
                    type="submit"
                    variant="primary"
                    size={size}
                    disabled={disabled || left > 0}
                    focusableWhenDisabled
                    data-continue-action=""
                  >
                    {t("web.goalStepUp.confirmAchieved")}
                  </Button>
                  {left > 0 && (
                    <span role="status">
                      {t("web.goalStepUp.toCheck", { count: left })}
                    </span>
                  )}
                </div>
                {card.needsPassword ? (
                  <Button
                    type="button"
                    variant="secondary"
                    size={size}
                    disabled={card.pending}
                    onClick={() => {
                      move("continue");
                      onMode("idle");
                    }}
                  >
                    {t("web.stepUp.back")}
                  </Button>
                ) : (
                  model.canNotYet && (
                    <Button
                      type="button"
                      variant="ghost"
                      size={size}
                      disabled={disabled}
                      data-decline-action=""
                      onClick={() => {
                        onMode("declining");
                      }}
                    >
                      {t("web.goalStepUp.notYet")}
                    </Button>
                  )
                )}
              </div>
            </form>
          )}
        </Card>
      )}
    </StepUpShell>
  );
}
