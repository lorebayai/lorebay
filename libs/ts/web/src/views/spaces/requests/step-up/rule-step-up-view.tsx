"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { isolateValues } from "@lorebay/ui/ltr-value";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { useId } from "react";

import { FrameWebBase } from "../../../../shell/app-frame";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import { initials } from "../../../people/members/model";
import { channelWords } from "../goal-outcome";
import {
  declineKnowledge,
  ReasonForm,
} from "../waiting-on-you/decision-reason";
import { KnowledgeProposal } from "../waiting-on-you/review-evidence";
import {
  initialCardState,
  type RuleStepUpCardState,
  type RuleStepUpDecidedChange,
  type RuleStepUpModel,
  type RuleStepUpOpenChange,
  type RuleStepUpSignInNotice,
} from "./rule-step-up-model";
import { Receipt } from "./step-up-view";
import {
  resolveDeclineError,
  StepUpShell,
  StepUpRefusal,
  StepUpPassword,
  useStepUpCardFocus,
} from "./step-up-shell";
import css from "./step-up.module.css";
import ruleCss from "./rule-step-up.module.css";

export type RuleStepUpViewProps = {
  model: RuleStepUpModel;
  webBase: string;
  phone: boolean;
  online: boolean;
  refreshFailed?: boolean;
  signInNotice?: RuleStepUpSignInNotice;
  cards: Readonly<Record<string, RuleStepUpCardState>>;
  navigation: RouteNavigation;
  onRetryOnline?: () => void;
  onReload?: () => void;
  onOpenConfirm: (changeId: string) => void;
  onCloseConfirm: (changeId: string) => void;
  onPasswordChange: (changeId: string, password: string) => void;
  onApprove: (change: RuleStepUpOpenChange) => void;
  onOpenDecline: (changeId: string) => void;
  onCloseDecline: (changeId: string) => void;
  onClearDeclineError: (changeId: string) => void;
  onDecline: (
    change: RuleStepUpOpenChange,
    reason: string,
    value: ReasonFieldValue,
  ) => void;
  onDismiss: (change: RuleStepUpOpenChange) => void;
};

export function RuleStepUpView({
  model,
  webBase,
  phone,
  online,
  refreshFailed = false,
  signInNotice,
  cards,
  navigation,
  onRetryOnline,
  onReload,
  onOpenConfirm,
  onCloseConfirm,
  onPasswordChange,
  onApprove,
  onOpenDecline,
  onCloseDecline,
  onClearDeclineError,
  onDecline,
  onDismiss,
}: RuleStepUpViewProps) {
  const t = useTranslations();
  const idBase = useId();
  const actionSize = phone ? "touch" : "lg";
  const { bindCard, pendingFocusRef } = useStepUpCardFocus(
    model.changes,
    cards,
  );

  const allDecided =
    model.changes.length > 0 &&
    model.changes.every(
      (change) => change.kind === "decided" || change.kind === "not_rule",
    );
  const askerName = model.asker.name;
  const title = t("web.requestStepUp.dialog.titleMultiple", {
    count: Math.max(1, model.changes.length),
  });

  function receiptTitle(status: RuleStepUpDecidedChange["status"]) {
    switch (status) {
      case "approved":
      case "resolved":
        return t("web.requestStepUp.dialog.decidedApproved");
      case "rejected":
        return t("web.requestStepUp.dialog.decidedRejected");
      case "dismissed":
        return t("web.requestStepUp.dialog.decidedDismissed");
      case "withdrawn":
        return t("web.requestStepUp.dialog.decidedWithdrawn");
      case "stale":
        return t("web.stepUp.decidedStale");
    }
  }

  return (
    <StepUpShell
      model={model}
      title={title}
      phone={phone}
      online={online}
      allDecided={allDecided}
      refreshFailed={refreshFailed}
      signInNotice={signInNotice}
      navigation={navigation}
      onRetryOnline={onRetryOnline}
    >
      <div className={ruleCss.cards}>
        {model.changes.map((change) => {
          const card = cards[change.id] ?? initialCardState;
          if (change.kind === "decided") {
            const actor = change.decidedBy
              ? {
                  name: change.decidedBy,
                  initials: initials(change.decidedBy),
                }
              : undefined;
            return (
              <Card
                key={change.id}
                ref={bindCard(change.id)}
                className={ruleCss.card}
              >
                <h2 className={ruleCss.cardTitle} dir="auto">
                  {isolateValues(change.title)}
                </h2>
                <Receipt
                  live
                  tone={
                    change.status === "approved" || change.status === "resolved"
                      ? "success"
                      : "info"
                  }
                  receipt={{
                    title: receiptTitle(change.status),
                    actor,
                    channel:
                      actor &&
                      (change.channel !== undefined ||
                        change.channel_code !== undefined)
                        ? channelWords(t, change)
                        : undefined,
                    time: change.time,
                    dateTime: change.decidedAt ?? undefined,
                  }}
                />
              </Card>
            );
          }

          if (change.kind === "not_rule") {
            return (
              <Card
                key={change.id}
                ref={bindCard(change.id)}
                className={ruleCss.card}
              >
                <h2 className={ruleCss.cardTitle} dir="auto">
                  {isolateValues(change.title)}
                </h2>
                <p className={css.next} data-settled-line="" tabIndex={-1}>
                  {t("web.requestStepUp.dialog.notRule")}
                </p>
              </Card>
            );
          }

          if (change.kind === "unlisted_open") {
            return (
              <Card
                key={change.id}
                ref={bindCard(change.id)}
                className={ruleCss.card}
              >
                <h2 className={ruleCss.cardTitle} dir="auto">
                  {isolateValues(change.title)}
                </h2>
                {!refreshFailed && (
                  <p className={css.next} data-settled-line="" tabIndex={-1}>
                    {t("web.requestStepUp.dialog.readOnly")}
                  </p>
                )}
              </Card>
            );
          }

          const titleId = `${idBase}-title-${change.id}`;
          const sectionId = `${idBase}-evidence-${change.id}`;
          const refusal = card.refusal;
          const mayAct =
            model.status === "pending" &&
            (change.canApprove || change.canDecline);
          const canConfirm = change.canApprove && !change.outdated;
          const disabled = !online || card.pending;

          return (
            <Card
              key={change.id}
              ref={bindCard(change.id)}
              className={ruleCss.card}
            >
              <h2 id={titleId} className={ruleCss.cardTitle} dir="auto">
                {isolateValues(change.title)}
              </h2>
              {change.rationale && (
                <figure className={css.claim}>
                  <figcaption>
                    {t("web.requestStepUp.dialog.claim", { name: askerName })}
                  </figcaption>
                  <blockquote>
                    <q dir="auto">{isolateValues(change.rationale)}</q>
                  </blockquote>
                </figure>
              )}
              <section
                id={sectionId}
                className={css.evidence}
                aria-label={t("web.requestStepUp.dialog.evidenceLabel")}
                aria-labelledby={`${sectionId} ${titleId}`}
              >
                <FrameWebBase.Provider value={webBase}>
                  <KnowledgeProposal
                    proposal={change.proposal}
                    entries={model.knowledgeEntries}
                    phone={phone}
                    headingLevel={3}
                    canDecline={change.canDecline && !change.isReversal}
                    around={{
                      named: true,
                      why: change.rationale ?? undefined,
                    }}
                    navigation={navigation}
                    spaceId={model.spaceId}
                  />
                </FrameWebBase.Provider>
              </section>
              <StepUpRefusal refusal={refusal} onReload={onReload} />
              {refreshFailed ? null : !mayAct ? (
                <p className={css.next} data-settled-line="" tabIndex={-1}>
                  {t("web.requestStepUp.dialog.readOnly")}
                </p>
              ) : card.mode === "declining" ? (
                <ReasonForm
                  form={{
                    label: t("web.requestStepUp.dialog.declineNote"),
                    variant: "optional",
                    options: declineKnowledge(t),
                    submit: t("web.requestStepUp.dialog.declineSubmit"),
                  }}
                  phone={phone}
                  stacked={phone}
                  actionSize={actionSize}
                  focused={{ disabled }}
                  disabled={disabled}
                  error={resolveDeclineError(t, card.declineError)}
                  onClearError={() => {
                    onClearDeclineError(change.id);
                  }}
                  send={(reason, value) => {
                    pendingFocusRef.current = {
                      changeId: change.id,
                      target: "settled",
                    };
                    onDecline(change, reason, value);
                  }}
                  cancel={() => {
                    pendingFocusRef.current = {
                      changeId: change.id,
                      target: "decline",
                    };
                    onCloseDecline(change.id);
                  }}
                />
              ) : card.mode === "confirming" && canConfirm ? (
                <form
                  className={ruleCss.confirmForm}
                  onSubmit={(event) => {
                    event.preventDefault();
                    if (disabled) return;
                    pendingFocusRef.current = {
                      changeId: change.id,
                      target: "settled",
                    };
                    onApprove(change);
                  }}
                >
                  {card.needsPassword && (
                    <StepUpPassword
                      value={card.password}
                      onChange={(value) => {
                        onPasswordChange(change.id, value);
                      }}
                    />
                  )}
                  <div className={css.actions} data-phone={phone || undefined}>
                    <Button
                      type="submit"
                      variant="primary"
                      size={actionSize}
                      disabled={disabled}
                      focusableWhenDisabled
                    >
                      {t("web.requestStepUp.dialog.approveRule")}
                    </Button>
                    <Button
                      type="button"
                      variant="secondary"
                      size={actionSize}
                      disabled={card.pending}
                      onClick={() => {
                        pendingFocusRef.current = {
                          changeId: change.id,
                          target: "continue",
                        };
                        onCloseConfirm(change.id);
                      }}
                    >
                      {t("web.stepUp.back")}
                    </Button>
                  </div>
                </form>
              ) : (
                <div className={css.actions} data-phone={phone || undefined}>
                  {canConfirm && (
                    <Button
                      type="button"
                      variant="primary"
                      size={actionSize}
                      disabled={disabled}
                      focusableWhenDisabled
                      data-continue-action=""
                      onClick={() => {
                        pendingFocusRef.current = {
                          changeId: change.id,
                          target: "confirm",
                        };
                        onOpenConfirm(change.id);
                      }}
                    >
                      {t("web.requestStepUp.dialog.continueToApproval")}
                    </Button>
                  )}
                  {change.canDecline && (
                    <Button
                      type="button"
                      variant="ghost"
                      size={actionSize}
                      disabled={disabled}
                      focusableWhenDisabled
                      data-decline-action=""
                      onClick={() => {
                        if (disabled) return;
                        if (change.isReversal) {
                          pendingFocusRef.current = {
                            changeId: change.id,
                            target: "settled",
                          };
                          onDismiss(change);
                        } else onOpenDecline(change.id);
                      }}
                    >
                      {change.isReversal
                        ? t("web.requestStepUp.dialog.dismiss")
                        : t("web.requestStepUp.dialog.decline")}
                    </Button>
                  )}
                </div>
              )}
            </Card>
          );
        })}
      </div>
    </StepUpShell>
  );
}
