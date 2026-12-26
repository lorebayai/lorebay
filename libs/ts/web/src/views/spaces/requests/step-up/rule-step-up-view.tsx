"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { isolateValues } from "@lorebay/ui/ltr-value";
import { Notice } from "@lorebay/ui/notice";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { useEffect, useId, useMemo, useRef } from "react";

import { FrameWebBase } from "../../../../shell/app-frame";
import { OfflineNotice } from "../../../../shell/state-view";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import { AccountPasswordField } from "../../../account/accounts/sign-up/account-parts";
import { initials } from "../../../people/members/model";
import {
  declineKnowledge,
  ReasonForm,
} from "../waiting-on-you/decision-reason";
import { KnowledgeProposal } from "../waiting-on-you/review-evidence";
import { Provenance } from "./evidence";
import {
  initialCardState,
  type RuleStepUpCardState,
  type RuleStepUpDecidedChange,
  type RuleStepUpModel,
  type RuleStepUpOpenChange,
  type RuleStepUpSignInNotice,
} from "./rule-step-up-model";
import { Frame, InboxLink, Receipt } from "./step-up-view";
import css from "./step-up.module.css";
import ruleCss from "./rule-step-up.module.css";

type FocusTarget = {
  changeId: string;
  target:
    | "confirm"
    | "password"
    | "receipt"
    | "continue"
    | "decline"
    | "refusal"
    | "settled";
};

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
  const cardElements = useRef(new Map<string, HTMLElement>());
  const refreshNotice = useRef<HTMLDivElement>(null);
  const signInNoticeElement = useRef<HTMLDivElement>(null);
  const pendingFocus = useRef<FocusTarget | null>(null);
  const previousNeedsPassword = useRef<Record<string, boolean>>({});
  const previousKinds = useRef<Record<string, string>>({});
  const previousRefusalCodes = useRef<Record<string, string | undefined>>({});

  useEffect(() => {
    for (const change of model.changes) {
      const prevKind = previousKinds.current[change.id];
      if (prevKind && prevKind !== "decided" && change.kind === "decided") {
        pendingFocus.current = { changeId: change.id, target: "receipt" };
      }
      previousKinds.current[change.id] = change.kind;

      const card = cards[change.id];
      const needsPassword = Boolean(card?.needsPassword);
      if (
        change.kind === "open" &&
        !previousNeedsPassword.current[change.id] &&
        needsPassword
      ) {
        pendingFocus.current = { changeId: change.id, target: "password" };
      }
      previousNeedsPassword.current[change.id] = needsPassword;

      const refusalCode = card?.refusal?.code;
      if (
        change.kind === "open" &&
        (refusalCode === "changed" || refusalCode === "refresh_failed") &&
        previousRefusalCodes.current[change.id] !== refusalCode
      ) {
        pendingFocus.current = { changeId: change.id, target: "refusal" };
      }
      previousRefusalCodes.current[change.id] = refusalCode;
    }

    const request = pendingFocus.current;
    if (!request) return;
    const card = cardElements.current.get(request.changeId);
    if (!card) return;
    let element: HTMLElement | null = null;
    if (request.target === "password") {
      element = card.querySelector<HTMLInputElement>('input[type="password"]');
    } else if (request.target === "confirm") {
      element = card.querySelector<HTMLButtonElement>('button[type="submit"]');
    } else if (request.target === "receipt") {
      element = card.querySelector<HTMLElement>("[role='status']");
    } else if (request.target === "refusal") {
      element = card.querySelector<HTMLElement>("[data-refusal-notice]");
    } else if (request.target === "settled") {
      element = card.querySelector<HTMLElement>("[data-settled-line]");
    } else if (request.target === "continue") {
      element = card.querySelector<HTMLButtonElement>("[data-continue-action]");
    } else {
      element = card.querySelector<HTMLButtonElement>("[data-decline-action]");
    }
    if (element) {
      element.focus();
      pendingFocus.current = null;
    } else if (
      request.target === "settled" &&
      !cards[request.changeId]?.pending
    ) {
      pendingFocus.current = null;
    }
  });

  useEffect(() => {
    if (!refreshFailed) return;
    pendingFocus.current = null;
    refreshNotice.current?.focus();
  }, [refreshFailed]);

  useEffect(() => {
    if (signInNotice) signInNoticeElement.current?.focus();
  }, [signInNotice]);

  const allDecided =
    model.changes.length > 0 &&
    model.changes.every(
      (change) => change.kind === "decided" || change.kind === "not_rule",
    );
  const askerName = model.asker.name;
  const title = t("web.requestStepUp.dialog.titleMultiple", {
    count: Math.max(1, model.changes.length),
  });

  const openingLine = useMemo(() => {
    if (!model.opener) return undefined;
    if (model.opener.kind === "cli") {
      return t("web.requestStepUp.dialog.openerCli");
    }
    return t("web.requestStepUp.dialog.openerTool", {
      tool: model.opener.name,
    });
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

  function signInNoticeText(notice: RuleStepUpSignInNotice) {
    switch (notice) {
      case "unfinished":
        return t("web.requestStepUp.dialog.signInUnfinished");
      case "too_long":
        return t("web.requestStepUp.dialog.signInTooLong");
      case "other_account":
        return t("web.requestStepUp.dialog.signInOtherAccount");
      case "cant_approve":
        return t("web.requestStepUp.dialog.signInCantApprove", {
          brand: t("brand"),
        });
      case "check_request":
        return t("web.requestStepUp.dialog.signInCheckRequest");
      case "check_request_expired":
        return t("web.requestStepUp.dialog.signInCheckRequestExpired");
      case "other_account_sent":
        return t("web.requestStepUp.dialog.signInOtherAccountSent");
      case "missing":
        return t("web.requestStepUp.dialog.signInMissing");
    }
  }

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
        return t("web.requestStepUp.dialog.decidedStale");
    }
  }

  const bindCard = (id: string) => (element: HTMLElement | null) => {
    if (element) cardElements.current.set(id, element);
    else cardElements.current.delete(id);
  };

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
      {model.hears && (
        <p className={css.next} dir="auto">
          {model.hears.kind === "both"
            ? t("web.requestStepUp.dialog.hearsBoth", {
                agent: model.hears.agent,
                person: model.hears.person,
              })
            : t("web.requestStepUp.dialog.hears", { name: model.hears.name })}
        </p>
      )}
      {!online && !allDecided && (
        <OfflineNotice onRetry={onRetryOnline}>
          {t("web.requestStepUp.dialog.offline")}
        </OfflineNotice>
      )}
      {signInNotice && !allDecided && (
        <div
          ref={signInNoticeElement}
          className={ruleCss.refreshNotice}
          tabIndex={-1}
        >
          <Notice
            tone={
              signInNotice === "check_request" ||
              signInNotice === "check_request_expired" ||
              signInNotice === "other_account_sent" ||
              signInNotice === "missing"
                ? "warning"
                : "danger"
            }
            role="alert"
          >
            {signInNoticeText(signInNotice)}
          </Notice>
        </div>
      )}
      {refreshFailed && (
        <div
          ref={refreshNotice}
          className={ruleCss.refreshNotice}
          tabIndex={-1}
        >
          <Notice tone="warning" role="status">
            {t("web.requestStepUp.dialog.recordedRefreshFailed")}
          </Notice>
        </div>
      )}
      {model.status === "withdrawn" && (
        <Notice
          tone="stale"
          title={t("web.requestStepUp.dialog.withdrawnTitle")}
        >
          {t("web.requestStepUp.dialog.withdrawnDetail")}
        </Notice>
      )}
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
                    channel: actor ? change.channel : undefined,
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
          const isPasswordRefusal =
            refusal?.code === "step_up.password_mismatch";
          const isLocked = refusal?.code === "sign_in.locked";
          const isRefreshFailed = refusal?.code === "refresh_failed";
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
              {refusal && (
                <div tabIndex={-1} data-refusal-notice="">
                  <Notice
                    tone={isRefreshFailed ? "warning" : "danger"}
                    role="alert"
                    action={
                      isRefreshFailed && onReload
                        ? {
                            label: t("web.requestStepUp.dialog.reload"),
                            onClick: onReload,
                          }
                        : undefined
                    }
                  >
                    <div className={ruleCss.refusalBody}>
                      {isLocked && refusal.retryAtLabel ? (
                        <p>
                          {t("web.requestStepUp.dialog.lockedRetryAt", {
                            time: refusal.retryAtLabel,
                          })}
                        </p>
                      ) : (
                        <p dir="auto">{refusal.detail}</p>
                      )}
                      {isPasswordRefusal && (
                        <p>{t("web.requestStepUp.dialog.stillOpen")}</p>
                      )}
                    </div>
                  </Notice>
                </div>
              )}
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
                  error={card.declineError}
                  onClearError={() => {
                    onClearDeclineError(change.id);
                  }}
                  send={(reason, value) => {
                    pendingFocus.current = {
                      changeId: change.id,
                      target: "settled",
                    };
                    onDecline(change, reason, value);
                  }}
                  cancel={() => {
                    pendingFocus.current = {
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
                    pendingFocus.current = {
                      changeId: change.id,
                      target: "settled",
                    };
                    onApprove(change);
                  }}
                >
                  {card.needsPassword && (
                    <AccountPasswordField
                      label={t("web.requestStepUp.dialog.passwordLabel")}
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
                      {t("web.requestStepUp.dialog.approveRule")}
                    </Button>
                    <Button
                      type="button"
                      variant="secondary"
                      size={actionSize}
                      disabled={card.pending}
                      onClick={() => {
                        pendingFocus.current = {
                          changeId: change.id,
                          target: "continue",
                        };
                        onCloseConfirm(change.id);
                      }}
                    >
                      {t("web.requestStepUp.dialog.back")}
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
                        pendingFocus.current = {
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
                          pendingFocus.current = {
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
      <InboxLink
        href={model.inboxHref}
        phone={phone}
        onNavigate={navigation.onNavigate}
      />
    </Frame>
  );
}
