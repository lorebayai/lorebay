"use client";

import { useTranslations } from "#translator";
import { AgentQuote } from "@lorebay/ui/agent-quote";
import { Button } from "@lorebay/ui/button";
import { FactList } from "@lorebay/ui/fact-list";
import { isolateValues } from "@lorebay/ui/ltr-value";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { personInitials } from "@lorebay/ui/person-initials";
import {
  isTextRead,
  ReadFirstButton,
  readFirstKey,
  TextEnd,
} from "@lorebay/ui/read-first";
import { PasswordStep } from "@lorebay/ui/step-up-gate";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import { initials } from "../../../people/members/model";
import { ApprovalBlock } from "../approval-block";
import { channelWords } from "../goal-outcome";
import { ReasonForm } from "../waiting-on-you/decision-reason";
import type {
  ApprovalStepUpModel,
  RuleStepUpCardState,
  RuleStepUpSignInNotice,
} from "./rule-step-up-model";
import { SheetDetails } from "./evidence";
import { Receipt } from "./step-up-view";
import {
  resolveDeclineError,
  SheetActions,
  StepUpRefusal,
  StepUpShell,
  useRequestFactRows,
  useStepUpCardFocus,
} from "./step-up-shell";
import css from "./step-up.module.css";
import cardCss from "./rule-step-up.module.css";

export function ApprovalStepUpView({
  model,
  phone,
  online,
  refreshFailed,
  signInNotice,
  decisionStatus,
  navigation,
  card,
  onApprove,
  onDecline,
  onMode,
  onPassword,
  onClearError,
  onRetryOnline,
  onReload,
}: {
  model: ApprovalStepUpModel;
  phone: boolean;
  online: boolean;
  refreshFailed?: boolean;
  signInNotice?: RuleStepUpSignInNotice;
  decisionStatus?: WriteOutcome;
  navigation: RouteNavigation;
  card: RuleStepUpCardState;
  onApprove: () => void;
  onDecline: (reason?: string) => void;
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
  const disabled = !online || card.pending;
  const detailRows = useRequestFactRows(model.opener, model.hears);
  const resolution = model.resolution;
  const move = (target: "confirm" | "decline" | "continue" | "settled") => {
    pendingFocusRef.current = { changeId: model.requestId, target };
  };
  const readKey = readFirstKey(
    "approval-step-up",
    model.spaceId ?? "",
    model.requestId,
    String(model.approveVersion ?? 0),
    model.approvePreview ?? "",
    model.gate,
    model.action,
    JSON.stringify(model.values),
    JSON.stringify(model.preview ?? []),
  );
  const quoteAgent =
    model.asker.kind === "agent"
      ? {
          name: model.asker.name,
          letter: model.asker.bareName
            ? personInitials(model.asker.bareName, 1)
            : undefined,
          tone: model.asker.tone,
        }
      : {
          name: model.asker.name,
          letter: model.asker.initials,
        };
  const declineDetail =
    resolution &&
    resolution.decision === "decline_request" &&
    resolution.outcome !== "Declined"
      ? resolution.outcome
      : undefined;

  const title =
    model.serverActed && model.action.trim()
      ? model.action
      : t("web.stepUp.approvalGateTitle");

  return (
    <StepUpShell
      model={model}
      kind="approval"
      title={title}
      online={online}
      allDecided={!pending}
      refreshFailed={refreshFailed}
      signInNotice={signInNotice}
      navigation={navigation}
      onRetryOnline={onRetryOnline}
    >
      {(model.status !== "withdrawn" || card.refusal) && (
        <div ref={bindCard(model.requestId)} className={cardCss.change}>
          {pending && model.readOnly && (
            <Notice tone="warning">{t("web.goalStepUp.readOnlyNotice")}</Notice>
          )}
          {model.status !== "withdrawn" && (
            <>
              <ApprovalBlock values={model.values} preview={model.preview} />
              {model.gate && (
                <p className={css.policy} dir="auto">
                  {isolateValues(model.gate)}
                </p>
              )}
              {!model.serverActed && model.action.trim() && (
                <AgentQuote
                  agent={quoteAgent}
                  text={model.action}
                  label={t("web.stepUp.approvalClaim")}
                  variant="inline"
                  defaultExpanded
                />
              )}
              {model.meanwhile && (
                <p className={css.next} dir="auto">
                  {t.rich("web.requests.requestDetail.meanwhile", {
                    quote: (chunks) => <bdi>{chunks}</bdi>,
                    v: () => <bdi>{isolateValues(model.meanwhile ?? "")}</bdi>,
                  })}
                </p>
              )}
              {pending && !model.readOnly && (
                <>
                  <p className={css.next} dir="auto">
                    {model.serverActed
                      ? t.rich("web.requests.requestDetail.afterApproveOnly", {
                          asker: model.asker.name,
                          who: (chunks) => <bdi>{chunks}</bdi>,
                        })
                      : t.rich("web.requests.requestDetail.afterApprove", {
                          asker: model.asker.name,
                          brand: t("brand"),
                          who: (chunks) => <bdi>{chunks}</bdi>,
                        })}
                  </p>
                  <TextEnd textKey={readKey} />
                </>
              )}
            </>
          )}
          {detailRows.length > 0 && (
            <SheetDetails phone={phone} backLabel={t("web.stepUp.back")}>
              <FactList variant="sheet" facts={detailRows} />
            </SheetDetails>
          )}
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
                  resolution.decision === "approve_request" ? "success" : "info"
                }
                receipt={{
                  title: t(
                    resolution.decision === "approve_request"
                      ? "web.requestStepUp.dialog.decidedApproved"
                      : "web.requestStepUp.dialog.decidedRejected",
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
                  detail: declineDetail,
                }}
              />
            ) : model.status === "withdrawn" ? null : (
              <Notice tone="stale" title={t("web.stepUp.decidedStale")}>
                {model.reason || undefined}
              </Notice>
            )
          ) : model.readOnly || refreshFailed ? null : card.mode ===
            "declining" ? (
            <ReasonForm
              form={{
                label: t("web.goalStepUp.whyDecline"),
                variant: "optional",
                options: [],
                submit: t("web.requestStepUp.dialog.declineSubmit"),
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
                onDecline(reason || undefined);
              }}
              cancel={() => {
                move("decline");
                onMode("idle");
              }}
            />
          ) : card.mode === "confirming" && card.needsPassword ? (
            <PasswordStep
              value={card.password}
              onValueChange={onPassword}
              onSubmit={() => {
                move("settled");
                onApprove();
              }}
              onBack={() => {
                move("continue");
                onMode("idle");
              }}
              confirmLabel={t("web.requestStepUp.dialog.approve")}
              loadingLabel={t("web.stepUp.approving")}
              disabled={!online}
              loading={card.pending}
            />
          ) : (
            (model.canApprove || model.canDecline) && (
              <SheetActions>
                {model.canDecline && (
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
                    {t("web.requestStepUp.dialog.decline")}
                  </Button>
                )}
                {model.canApprove && (
                  <ReadFirstButton
                    textKey={readKey}
                    type="button"
                    variant="primary"
                    size="page-action"
                    disabled={disabled}
                    loading={card.pending}
                    focusableWhenDisabled
                    data-continue-action=""
                    onClick={() => {
                      if (disabled || !isTextRead(readKey)) return;
                      move("settled");
                      onApprove();
                    }}
                  >
                    {t("web.requestStepUp.dialog.approve")}
                  </ReadFirstButton>
                )}
              </SheetActions>
            )
          )}
        </div>
      )}
    </StepUpShell>
  );
}
