"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { isolateValues } from "@lorebay/ui/ltr-value";
import { Notice } from "@lorebay/ui/notice";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { useMemo } from "react";

import type { KnowledgeReview } from "../../../../api/decision-review";
import { FrameWebBase } from "../../../../shell/app-frame";
import { OfflineNotice } from "../../../../shell/state-view";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import { AccountPasswordField } from "../../../account/accounts/sign-up/account-parts";
import {
  declineKnowledge,
  ReasonForm,
} from "../waiting-on-you/decision-reason";
import { KnowledgeProposal } from "../waiting-on-you/review-evidence";
import { Provenance } from "./evidence";
import {
  initialCardState,
  type RuleStepUpCardState,
  type RuleStepUpChange,
  type RuleStepUpModel,
  type RuleStepUpOpenChange,
} from "./rule-step-up-model";
import { Frame, InboxLink, Receipt } from "./step-up-view";
import css from "./step-up.module.css";
import ruleCss from "./rule-step-up.module.css";

type PreservedProposal = KnowledgeReview & {
  complete: boolean;
  previousBody?: string;
};

export type RuleStepUpViewProps = {
  model: RuleStepUpModel;
  webBase: string;
  phone: boolean;
  online: boolean;
  cards: Readonly<Record<string, RuleStepUpCardState>>;
  preserved?: Readonly<Record<string, PreservedProposal>>;
  navigation: RouteNavigation;
  onRetryOnline?: () => void;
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

const initialsOf = (name: string) =>
  name
    .trim()
    .split(/\s+/)
    .slice(0, 2)
    .map((part) => part[0]?.toUpperCase() ?? "")
    .join("") || "?";

export function RuleStepUpView({
  model,
  webBase,
  phone,
  online,
  cards,
  preserved,
  navigation,
  onRetryOnline,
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
  const actionSize = phone ? "touch" : "lg";
  const allDecided =
    model.changes.length > 0 &&
    model.changes.every((change) => change.kind === "decided");
  const askerName = model.asker.name;
  const title = t("web.requests.stepUp.titleMultiple", {
    count: Math.max(1, model.changes.length),
  });

  const openingLine = useMemo(() => {
    if (!model.opener) return undefined;
    if (model.opener.kind === "cli") {
      return t("web.requests.stepUp.openerCli");
    }
    return t("web.requests.stepUp.openerTool", { tool: model.opener.name });
  }, [model.opener, t]);

  const provenanceAsker = useMemo(
    () =>
      model.asker.kind === "agent"
        ? {
            kind: "agent" as const,
            name: model.asker.name,
            sponsor: model.asker.sponsorName,
            harness: model.asker.harness,
            tone: model.asker.tone,
          }
        : {
            kind: "person" as const,
            name: model.asker.name,
            initials: model.asker.initials,
          },
    [model.asker],
  );

  function receiptTitle(
    status: Exclude<
      RuleStepUpChange["kind"] extends never ? never : string,
      ""
    >,
  ) {
    switch (status) {
      case "approved":
      case "resolved":
        return t("web.requests.stepUp.decidedApproved");
      case "rejected":
        return t("web.requests.stepUp.decidedRejected");
      case "dismissed":
        return t("web.requests.stepUp.decidedDismissed");
      case "withdrawn":
        return t("web.requests.stepUp.decidedWithdrawn");
      default:
        return t("web.requests.stepUp.decidedStale");
    }
  }

  return (
    <Frame title={title} wide>
      <Provenance
        request={{
          asker: provenanceAsker,
          age: model.age,
          requestKey: model.requestKey ?? undefined,
          target: model.target,
        }}
        showOpening={!allDecided}
        showTargetKey={false}
        openingLine={openingLine}
        navigation={navigation}
      />
      <p className={css.next} dir="auto">
        {t("web.requests.stepUp.hears", { name: askerName })}
      </p>
      {!online && !allDecided && (
        <OfflineNotice onRetry={onRetryOnline}>
          {t("web.requests.stepUp.offline")}
        </OfflineNotice>
      )}
      {model.status === "withdrawn" && (
        <Notice tone="stale" title={t("web.requests.stepUp.withdrawnTitle")}>
          {t("web.requests.stepUp.withdrawnDetail")}
        </Notice>
      )}
      <div className={ruleCss.cards}>
        {model.changes.map((change) => {
          const card = cards[change.id] ?? initialCardState;
          if (change.kind === "decided") {
            return (
              <Card key={change.id} className={ruleCss.card}>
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
                    actor: {
                      name: change.decidedBy,
                      initials: initialsOf(change.decidedBy),
                    },
                    channel: change.channel,
                    time: change.time,
                    dateTime: change.decidedAt ?? undefined,
                  }}
                />
              </Card>
            );
          }

          if (change.kind === "unlisted_open") {
            const kept = preserved?.[change.id];
            return (
              <Card key={change.id} className={ruleCss.card}>
                <h2 className={ruleCss.cardTitle} dir="auto">
                  {isolateValues(change.title)}
                </h2>
                {change.rationale && (
                  <figure className={css.claim}>
                    <figcaption>
                      {t("web.requests.stepUp.claim", { name: askerName })}
                    </figcaption>
                    <blockquote>
                      <q dir="auto">{isolateValues(change.rationale)}</q>
                    </blockquote>
                  </figure>
                )}
                {kept && (
                  <section
                    className={css.evidence}
                    aria-label={t("web.requests.stepUp.evidenceLabel")}
                  >
                    <FrameWebBase.Provider value={webBase}>
                      <KnowledgeProposal
                        proposal={kept}
                        phone={phone}
                        headingLevel={3}
                        around={{
                          named: true,
                          why: change.rationale ?? undefined,
                        }}
                        navigation={navigation}
                        spaceId={model.spaceId}
                      />
                    </FrameWebBase.Provider>
                  </section>
                )}
                <p className={css.next}>{t("web.requests.stepUp.readOnly")}</p>
              </Card>
            );
          }

          const refusal = card.refusal;
          const isPasswordRefusal =
            refusal?.code === "step_up.password_mismatch";
          const isLocked = refusal?.code === "sign_in.locked";
          const mayAct =
            model.status === "pending" &&
            (change.canApprove || change.canDecline);
          const disabled = !online || card.pending;

          return (
            <Card key={change.id} className={ruleCss.card}>
              <h2 className={ruleCss.cardTitle} dir="auto">
                {isolateValues(change.title)}
              </h2>
              {change.rationale && (
                <figure className={css.claim}>
                  <figcaption>
                    {t("web.requests.stepUp.claim", { name: askerName })}
                  </figcaption>
                  <blockquote>
                    <q dir="auto">{isolateValues(change.rationale)}</q>
                  </blockquote>
                </figure>
              )}
              <section
                className={css.evidence}
                aria-label={t("web.requests.stepUp.evidenceLabel")}
              >
                <FrameWebBase.Provider value={webBase}>
                  <KnowledgeProposal
                    proposal={change.proposal}
                    phone={phone}
                    headingLevel={3}
                    around={{
                      named: true,
                      why: change.rationale ?? undefined,
                    }}
                    navigation={navigation}
                    spaceId={model.spaceId}
                  />
                </FrameWebBase.Provider>
              </section>
              {refusal && (
                <Notice tone="danger" role="alert">
                  <div className={ruleCss.refusalBody}>
                    <p dir="auto">{refusal.detail}</p>
                    {isPasswordRefusal && (
                      <p>{t("web.requests.stepUp.stillOpen")}</p>
                    )}
                    {isLocked && refusal.retryAtLabel && (
                      <p>
                        {t("web.requests.stepUp.retryAt", {
                          time: refusal.retryAtLabel,
                        })}
                      </p>
                    )}
                  </div>
                </Notice>
              )}
              {!mayAct ? (
                <p className={css.next}>{t("web.requests.stepUp.readOnly")}</p>
              ) : card.mode === "declining" ? (
                <ReasonForm
                  form={{
                    label: t("web.requests.stepUp.declineNote"),
                    variant: "optional",
                    options: declineKnowledge(t),
                    duplicatePlaceholder: t(
                      "web.requests.stepUp.duplicatePlaceholder",
                    ),
                    submit: t("web.requests.stepUp.declineSubmit"),
                  }}
                  phone={phone}
                  stacked={phone}
                  actionSize={actionSize}
                  disabled={disabled}
                  error={card.declineError}
                  onClearError={() => {
                    onClearDeclineError(change.id);
                  }}
                  send={(reason, value) => {
                    onDecline(change, reason, value);
                  }}
                  cancel={() => {
                    onCloseDecline(change.id);
                  }}
                />
              ) : card.mode === "confirming" ? (
                <form
                  className={ruleCss.confirmForm}
                  onSubmit={(event) => {
                    event.preventDefault();
                    if (disabled) return;
                    onApprove(change);
                  }}
                >
                  {card.needsPassword && (
                    <AccountPasswordField
                      label={t("web.requests.stepUp.passwordLabel")}
                      required
                      autoComplete="current-password"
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
                      {t("web.requests.stepUp.approveRule")}
                    </Button>
                    <Button
                      type="button"
                      variant="secondary"
                      size={actionSize}
                      disabled={card.pending}
                      onClick={() => {
                        onCloseConfirm(change.id);
                      }}
                    >
                      {t("web.requests.stepUp.back")}
                    </Button>
                  </div>
                </form>
              ) : (
                <div className={css.actions} data-phone={phone || undefined}>
                  {change.canApprove && !change.outdated && (
                    <Button
                      type="button"
                      variant="primary"
                      size={actionSize}
                      disabled={disabled}
                      focusableWhenDisabled
                      onClick={() => {
                        onOpenConfirm(change.id);
                      }}
                    >
                      {t("web.requests.stepUp.continueToApproval")}
                    </Button>
                  )}
                  {change.canDecline && (
                    <Button
                      type="button"
                      variant="secondary"
                      size={actionSize}
                      disabled={disabled}
                      focusableWhenDisabled
                      onClick={() => {
                        if (change.isReversal) onDismiss(change);
                        else onOpenDecline(change.id);
                      }}
                    >
                      {change.isReversal
                        ? t("web.requests.stepUp.dismiss")
                        : t("web.requests.stepUp.decline")}
                    </Button>
                  )}
                </div>
              )}
            </Card>
          );
        })}
      </div>
      <InboxLink
        href={model.inboxHref}
        phone={phone}
        onNavigate={navigation.onNavigate}
      />
    </Frame>
  );
}
