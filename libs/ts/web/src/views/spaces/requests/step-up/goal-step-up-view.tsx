"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { FactList } from "@lorebay/ui/fact-list";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { SheetBand } from "@lorebay/ui/sheet-band";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import { ReasonForm } from "../waiting-on-you/decision-reason";
import { channelWords } from "../goal-outcome";
import { initials } from "../../../people/members/model";
import { ProofCheck, SheetDetails } from "./evidence";
import { claimedChecks, matchedClaimPasses } from "./model";
import {
  stepUpCardId,
  type GoalStepUpModel,
  type RuleStepUpCardState,
  type RuleStepUpSignInNotice,
} from "./rule-step-up-model";
import { Receipt } from "./step-up-view";
import { GoalLinkQuestion } from "./goal-step-up-link-view";
import {
  resolveDeclineError,
  SheetActions,
  StepUpShell,
  StepUpRefusal,
  StepUpConfirmationForm,
  useRequestFactRows,
  useStepUpCardFocus,
} from "./step-up-shell";
import css from "./step-up.module.css";
import cardCss from "./rule-step-up.module.css";

export type GoalStepUpViewProps = {
  model: GoalStepUpModel;
  webBase: string;
  phone: boolean;
  online: boolean;
  refreshFailed?: boolean;
  signInNotice?: RuleStepUpSignInNotice;
  decisionStatus?: WriteOutcome;
  navigation: RouteNavigation;
  card: RuleStepUpCardState;
  passes: ReadonlySet<string>;
  onPasses: (key: string, checked: boolean) => void;
  onConfirm: () => void;
  onNotYet: (reason: string) => void;
  onMode: (mode: RuleStepUpCardState["mode"]) => void;
  onPassword: (value: string) => void;
  onClearError: () => void;
  onRenewEvidence?: (
    token: string,
    signal: AbortSignal,
  ) => Promise<"renewed" | "refused" | "fault">;
  onRetryOnline?: () => void;
  onReload?: () => void;
};

export function GoalStepUpView(props: GoalStepUpViewProps) {
  return props.model.goalLink ? (
    <GoalLinkQuestion {...props} link={props.model.goalLink} />
  ) : (
    <RequestGoalQuestion {...props} />
  );
}

function RequestGoalQuestion({
  model,
  webBase,
  phone,
  online,
  refreshFailed,
  signInNotice,
  decisionStatus,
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
}: GoalStepUpViewProps) {
  const t = useTranslations();
  const cardId = stepUpCardId(model);
  const pending = model.status === "pending";
  const { bindCard, pendingFocusRef } = useStepUpCardFocus(
    [{ id: cardId, kind: pending ? "open" : "decided" }],
    { [cardId]: card },
  );
  const preview = model.preview;
  const left = preview
    ? claimedChecks(preview).length - matchedClaimPasses(preview, passes).length
    : 0;
  const disabled = !online || card.pending;
  const detailRows = useRequestFactRows(model.opener, model.hears);
  const resolution = model.resolution;
  const move = (target: "confirm" | "decline" | "continue" | "settled") => {
    pendingFocusRef.current = { changeId: cardId, target };
  };
  return (
    <StepUpShell
      model={model}
      kind="goal"
      title={t("web.goalStepUp.goalTitle", { goal: model.target.title })}
      online={online}
      allDecided={!pending}
      refreshFailed={refreshFailed}
      signInNotice={signInNotice}
      navigation={navigation}
      onRetryOnline={onRetryOnline}
    >
      {(model.status !== "withdrawn" || card.refusal) && (
        <div ref={bindCard(cardId)} className={cardCss.change}>
          {preview && (
            <>
              <SheetBand>
                {preview.effects.map((effect) => (
                  <p key={effect}>{effect}</p>
                ))}
              </SheetBand>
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
                  />
                ))}
              </ul>
              {!!preview.spend.length && (
                <div>
                  {preview.spend.map((line) => (
                    <p key={line} className={css.policy}>
                      {line}
                    </p>
                  ))}
                </div>
              )}
            </>
          )}
          <SheetDetails phone={phone} backLabel={t("web.stepUp.back")}>
            {detailRows.length > 0 && (
              <FactList variant="sheet" facts={detailRows} />
            )}
          </SheetDetails>
          <StepUpRefusal refusal={card.refusal} onReload={onReload} />
          <OutcomeLine
            outcome={
              resolution && decisionStatus?.kind === "accepted"
                ? undefined
                : decisionStatus
            }
          />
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
                  channel: channelWords(t, resolution),
                  time: model.time,
                  dateTime: model.decidedAt ?? undefined,
                  detail:
                    resolution.decision === "not_yet_goal"
                      ? resolution.outcome
                      : undefined,
                }}
              />
            ) : model.status === "withdrawn" ? null : (
              <Notice tone="stale" title={t("web.stepUp.decidedStale")}>
                {model.reason || undefined}
              </Notice>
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
              actionSize="page-action"
              footer={SheetActions}
              focused={{ disabled, focusOnOpen: true }}
              disabled={disabled}
              error={resolveDeclineError(t, card.declineError)}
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
            <StepUpConfirmationForm
              className={cardCss.confirmForm}
              password={
                card.needsPassword
                  ? { value: card.password, onChange: onPassword }
                  : undefined
              }
              canConfirm={() => !disabled && left === 0}
              onConfirm={() => {
                move("settled");
                onConfirm();
              }}
            >
              {left > 0 && (
                <p className={css.count} role="status">
                  {t("web.goalStepUp.toCheck", { count: left })}
                </p>
              )}
              <SheetActions>
                <Button
                  type="submit"
                  variant="primary"
                  size="page-action"
                  disabled={disabled || left > 0}
                  focusableWhenDisabled
                  data-continue-action=""
                >
                  {t("web.goalStepUp.confirmAchieved")}
                </Button>
                {card.needsPassword ? (
                  <Button
                    type="button"
                    variant="secondary"
                    size="page-action"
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
                      variant="secondary"
                      size="page-action"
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
              </SheetActions>
            </StepUpConfirmationForm>
          )}
        </div>
      )}
    </StepUpShell>
  );
}
