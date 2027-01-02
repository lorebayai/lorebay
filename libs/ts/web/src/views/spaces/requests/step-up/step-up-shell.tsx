"use client";
import { useTranslations } from "#translator";
import { DialogFooter } from "@lorebay/ui/dialog";
import type { Translate } from "@lorebay/ui/messages";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { Notice } from "@lorebay/ui/notice";
import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { refusalText } from "../../../../shell/action-result";
import { OfflineNotice } from "../../../../shell/state-view";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import { Provenance, RuleActionsMenu } from "./evidence";
import { AccountPasswordField } from "../../../account/accounts/sign-up/account-parts";
import { BackLink, Frame } from "./step-up-view";
import type {
  StepUpShared,
  RuleStepUpDeclineError,
  RuleStepUpSignInNotice,
  RuleStepUpRefusal,
  RuleStepUpCardState,
} from "./rule-step-up-model";
import css from "./step-up.module.css";
import ruleCss from "./rule-step-up.module.css";

export function StepUpShell({
  model,
  title,
  headingId,
  subtitle,
  kind = "rule",
  provenanceWording,
  hideAskerPrefix = false,
  hideTopActions = false,
  visuallyHiddenTitle = false,
  isReversal = false,
  online,
  allDecided,
  refreshFailed,
  signInNotice,
  decisionStatus,
  navigation,
  onRetryOnline,
  onReload,
  frame,
  children,
}: {
  model: StepUpShared & { goalLink?: object };
  title: string;
  headingId?: string;
  subtitle?: ReactNode;
  kind?: "rule" | "goal" | "goal-decision" | "approval";
  provenanceWording?: "asksForApproval" | "asks" | "hasBeenTold";
  hideAskerPrefix?: boolean;
  hideTopActions?: boolean;
  visuallyHiddenTitle?: boolean;
  isReversal?: boolean;
  online: boolean;
  allDecided: boolean;
  refreshFailed?: boolean;
  signInNotice?: RuleStepUpSignInNotice;
  decisionStatus?: WriteOutcome;
  navigation: RouteNavigation;
  onRetryOnline?: () => void;
  onReload?: () => void;
  frame?: Pick<
    ComponentProps<typeof Frame>,
    | "back"
    | "beforeCard"
    | "className"
    | "heading"
    | "showWordmark"
    | "status"
    | "who"
  >;
  children: ReactNode;
}) {
  const t = useTranslations();
  const refreshNotice = useRef<HTMLDivElement>(null);
  const signInNoticeElement = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (refreshFailed) refreshNotice.current?.focus();
  }, [refreshFailed]);
  useEffect(() => {
    if (signInNotice) signInNoticeElement.current?.focus();
  }, [signInNotice]);
  const provenanceAsker = useMemo(
    () =>
      model.asker.kind === "agent"
        ? {
            kind: "agent" as const,
            name: model.asker.name,
            sponsor: model.asker.sponsorName,
            bareName: model.asker.bareName,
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
        return t("web.stepUp.signInUnfinished");
      case "too_long":
        return t("web.stepUp.signInTooLong");
      case "other_account":
        return t("web.stepUp.signInOtherAccount");
      case "cant_approve":
        return t(
          kind === "goal-decision"
            ? "web.goalStepUp.decisionSignInCantApprove"
            : kind === "goal"
              ? "web.goalStepUp.signInCantApprove"
              : kind === "approval"
                ? "web.stepUp.approvalSignInCantApprove"
                : "web.requestStepUp.dialog.signInCantApprove",
          {
            brand: t("brand"),
            kind,
            refusal: isReversal ? "dismiss" : "decline",
          },
        );
      case "check_request":
        if (model.goalLink) return t("web.goalStepUp.linkCheckOutcome");
        return t(
          kind === "goal-decision"
            ? "web.goalStepUp.decisionSignInCheckRequest"
            : kind === "goal"
              ? "web.goalStepUp.signInCheckRequest"
              : "web.requestStepUp.dialog.signInCheckRequest",
          { kind },
        );
      case "check_request_expired":
        if (model.goalLink) return t("web.goalStepUp.linkCheckOutcomeExpired");
        return t(
          kind === "goal-decision"
            ? "web.goalStepUp.decisionSignInCheckRequestExpired"
            : kind === "goal"
              ? "web.goalStepUp.signInCheckRequestExpired"
              : "web.requestStepUp.dialog.signInCheckRequestExpired",
          { kind },
        );
      case "other_account_sent":
        if (model.goalLink) return t("web.goalStepUp.linkOtherAccountSent");
        return t(
          kind === "goal-decision"
            ? "web.goalStepUp.decisionSignInOtherAccountSent"
            : kind === "goal"
              ? "web.goalStepUp.signInOtherAccountSent"
              : "web.requestStepUp.dialog.signInOtherAccountSent",
          { kind },
        );
      case "missing":
        return t(
          model.goalLink
            ? "web.goalStepUp.linkSignInMissing"
            : "web.stepUp.signInMissing",
        );
    }
  }

  const framed = kind === "rule" || kind === "approval";
  return (
    <Frame
      title={title}
      headingId={headingId}
      subtitle={subtitle}
      inFrame={framed}
      visuallyHiddenTitle={visuallyHiddenTitle}
      className={
        framed
          ? kind === "approval"
            ? [ruleCss.rulePage, ruleCss.approvalPage].filter(Boolean).join(" ")
            : ruleCss.rulePage
          : undefined
      }
      back={
        <BackLink
          href={model.inboxHref}
          onNavigate={navigation.onNavigate}
          iconOnly={kind === "rule"}
          label={kind === "approval" ? t("web.stepUp.inboxBack") : undefined}
          compactPhoneLabel={kind === "approval"}
        />
      }
      topActions={
        framed && !hideTopActions ? (
          <RuleActionsMenu
            targetHref={model.target.href}
            inboxHref={model.openInInboxHref ?? model.inboxHref}
            navigation={navigation}
          />
        ) : undefined
      }
      who={
        <Provenance
          request={{
            asker: provenanceAsker,
            age: model.age,
            requestKey: model.requestKey ?? undefined,
            target: model.target,
          }}
          compactRule={framed}
          compactWording={
            provenanceWording ??
            (kind === "approval" ? "asks" : "asksForApproval")
          }
          compactInline={kind === "approval"}
          showInlineMenu={kind === "rule"}
          hideAskerPrefix={hideAskerPrefix}
          inboxHref={
            framed ? (model.openInInboxHref ?? model.inboxHref) : undefined
          }
          showTargetKey={kind === "goal" || kind === "goal-decision"}
          navigation={navigation}
        />
      }
      {...frame}
    >
      {!online && !allDecided && (
        <OfflineNotice onRetry={onRetryOnline}>
          {t("web.stepUp.offline")}
        </OfflineNotice>
      )}
      {signInNotice && !allDecided && (
        <div ref={signInNoticeElement} tabIndex={-1}>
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
          tabIndex={-1}
          className={ruleCss.programmaticFocus}
        >
          <Notice
            tone="warning"
            role="status"
            action={
              onReload
                ? { label: t("web.stepUp.reload"), onClick: onReload }
                : undefined
            }
          >
            {t("web.stepUp.recordedRefreshFailed")}
          </Notice>
        </div>
      )}
      {model.status === "withdrawn" && kind !== "approval" && (
        <Notice tone="stale" title={t("web.stepUp.withdrawnTitle")}>
          {model.reason ?? t("web.stepUp.withdrawnDetail")}
        </Notice>
      )}
      <OutcomeLine
        outcome={
          allDecided && decisionStatus?.kind === "accepted"
            ? undefined
            : decisionStatus
        }
      />
      {children}
    </Frame>
  );
}

/** Labeled opener and recipient rows for a step-up sheet's Details. */
export function useRequestFactRows(
  opener: StepUpShared["opener"],
  hears: StepUpShared["hears"],
) {
  const t = useTranslations();
  const rows = [];
  if (opener) {
    rows.push({
      id: "opener",
      label: t("web.stepUp.openedFromLabel"),
      value: (
        <bdi>
          {opener.kind === "cli" ? t("web.stepUp.commandLine") : opener.name}
        </bdi>
      ),
    });
  }
  if (hears) {
    rows.push({
      id: "hears",
      label: t("web.stepUp.notifiedLabel"),
      value: (
        <bdi>
          {hears.kind === "both"
            ? t("web.stepUp.hearsBothValue", {
                agent: hears.agent,
                person: hears.person,
              })
            : hears.name}
        </bdi>
      ),
    });
  }
  return rows;
}

/** The buttons that end a sheet: two share its width, one takes it all. */
export function SheetActions({ children }: { children: ReactNode }) {
  return (
    <DialogFooter className={css.sheetActions} data-ends-as-dialog="">
      {children}
    </DialogFooter>
  );
}

export function resolveDeclineError(
  t: Translate,
  error?: RuleStepUpDeclineError,
): string | undefined {
  if (!error || typeof error === "string") return error;
  return (
    refusalText(t, error) ??
    (error.fallbackKey
      ? t(error.fallbackKey, { brand: t("brand") })
      : undefined)
  );
}

export function StepUpRefusal({
  refusal,
  onReload,
  request = true,
}: {
  refusal?: RuleStepUpRefusal;
  onReload?: () => void;
  request?: boolean;
}) {
  const t = useTranslations();
  if (!refusal) return null;
  const isRefreshFailed = refusal.code === "refresh_failed";
  return (
    <div tabIndex={-1} data-refusal-notice="">
      <Notice
        tone={isRefreshFailed ? "warning" : "danger"}
        role="alert"
        action={
          isRefreshFailed && onReload
            ? { label: t("web.stepUp.reload"), onClick: onReload }
            : undefined
        }
      >
        <div className={ruleCss.refusalBody}>
          {refusal.code === "sign_in.locked" && refusal.retryAtLabel ? (
            <p>
              {t("web.stepUp.lockedRetryAt", { time: refusal.retryAtLabel })}
            </p>
          ) : (
            <p dir="auto">
              {refusalText(t, refusal) ??
                (refusal.fallbackKey
                  ? t(refusal.fallbackKey, { brand: t("brand") })
                  : undefined)}
            </p>
          )}
          {request && refusal.code === "step_up.password_mismatch" && (
            <p>{t("web.stepUp.stillOpen")}</p>
          )}
        </div>
      </Notice>
    </div>
  );
}

export function StepUpConfirmationForm({
  className,
  password,
  canConfirm,
  onConfirm,
  children,
}: {
  className?: string;
  password?: {
    value: string;
    label?: string;
    onChange: (value: string) => void;
  };
  canConfirm: () => boolean;
  onConfirm: () => void;
  children: ReactNode;
}) {
  const t = useTranslations();
  const [passwordMissing, setPasswordMissing] = useState(false);
  if (!password && passwordMissing) setPasswordMissing(false);
  return (
    <form
      className={[css.confirmationForm, className].filter(Boolean).join(" ")}
      noValidate
      onSubmit={(event) => {
        event.preventDefault();
        if (!canConfirm()) return;
        if (password && !password.value) {
          setPasswordMissing(true);
          const field = event.currentTarget.elements.namedItem("password");
          if (field instanceof HTMLInputElement) field.focus();
          return;
        }
        onConfirm();
      }}
    >
      {password && (
        <AccountPasswordField
          label={password.label ?? t("web.stepUp.passwordLabel")}
          autoComplete="current-password"
          value={password.value}
          error={passwordMissing ? t("web.stepUp.passwordMissing") : undefined}
          onChange={(value) => {
            setPasswordMissing(false);
            password.onChange(value);
          }}
        />
      )}
      {children}
    </form>
  );
}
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

export function useStepUpCardFocus(
  changes: readonly { id: string; kind: string }[],
  cards: Readonly<Record<string, RuleStepUpCardState>>,
) {
  const cardElements = useRef(new Map<string, HTMLElement>());
  const pendingFocusRef = useRef<FocusTarget | null>(null);
  const previousNeedsPassword = useRef<Record<string, boolean>>({});
  const previousKinds = useRef<Record<string, string>>({});
  const previousRefusalCodes = useRef<Record<string, string | undefined>>({});

  useEffect(() => {
    for (const change of changes) {
      const prevKind = previousKinds.current[change.id];
      if (prevKind && prevKind !== "decided" && change.kind === "decided") {
        pendingFocusRef.current = { changeId: change.id, target: "receipt" };
      }
      previousKinds.current[change.id] = change.kind;

      const card = cards[change.id];
      const needsPassword = Boolean(card?.needsPassword);
      if (
        change.kind === "open" &&
        !previousNeedsPassword.current[change.id] &&
        needsPassword
      ) {
        pendingFocusRef.current = { changeId: change.id, target: "password" };
      }
      previousNeedsPassword.current[change.id] = needsPassword;

      const refusalCode = card?.refusal?.code;
      if (
        change.kind === "open" &&
        (refusalCode === "changed" || refusalCode === "refresh_failed") &&
        previousRefusalCodes.current[change.id] !== refusalCode
      ) {
        pendingFocusRef.current = { changeId: change.id, target: "refusal" };
      }
      previousRefusalCodes.current[change.id] = refusalCode;
    }

    const request = pendingFocusRef.current;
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
      pendingFocusRef.current = null;
    } else if (
      request.target === "settled" &&
      !cards[request.changeId]?.pending
    ) {
      pendingFocusRef.current = null;
    }
  });

  const bindCard = (id: string) => (element: HTMLElement | null) => {
    if (element) cardElements.current.set(id, element);
    else cardElements.current.delete(id);
  };

  return { bindCard, pendingFocusRef };
}
