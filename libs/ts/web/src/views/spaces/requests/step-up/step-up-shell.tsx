"use client";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Notice } from "@lorebay/ui/notice";
import { useEffect, useMemo, useRef, type ReactNode } from "react";
import { refusalText } from "../../../../shell/action-result";
import { OfflineNotice } from "../../../../shell/state-view";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import { Provenance } from "./evidence";
import { AccountPasswordField } from "../../../account/accounts/sign-up/account-parts";
import { Frame, InboxLink } from "./step-up-view";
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
  kind = "rule",
  phone,
  online,
  allDecided,
  refreshFailed,
  signInNotice,
  navigation,
  onRetryOnline,
  children,
}: {
  model: StepUpShared;
  title: string;
  kind?: "rule" | "goal";
  phone: boolean;
  online: boolean;
  allDecided: boolean;
  refreshFailed?: boolean;
  signInNotice?: RuleStepUpSignInNotice;
  navigation: RouteNavigation;
  onRetryOnline?: () => void;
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
  const openingLine = useMemo(() => {
    if (!model.opener) return undefined;
    if (model.opener.kind === "cli") {
      return t("web.stepUp.openerCli");
    }
    return t("web.stepUp.openerTool", { tool: model.opener.name });
  }, [model.opener, t]);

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
          kind === "goal"
            ? "web.goalStepUp.signInCantApprove"
            : "web.requestStepUp.dialog.signInCantApprove",
          {
            brand: t("brand"),
            kind,
          },
        );
      case "check_request":
        return t(
          kind === "goal"
            ? "web.goalStepUp.signInCheckRequest"
            : "web.requestStepUp.dialog.signInCheckRequest",
          { kind },
        );
      case "check_request_expired":
        return t(
          kind === "goal"
            ? "web.goalStepUp.signInCheckRequestExpired"
            : "web.requestStepUp.dialog.signInCheckRequestExpired",
          { kind },
        );
      case "other_account_sent":
        return t(
          kind === "goal"
            ? "web.goalStepUp.signInOtherAccountSent"
            : "web.requestStepUp.dialog.signInOtherAccountSent",
          { kind },
        );
      case "missing":
        return t("web.stepUp.signInMissing");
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
        showTargetKey={kind === "goal"}
        openingLine={openingLine}
        navigation={navigation}
      />
      {model.hears && (
        <p className={css.next} dir="auto">
          {model.hears.kind === "both"
            ? t("web.stepUp.hearsBoth", {
                agent: model.hears.agent,
                person: model.hears.person,
              })
            : t("web.stepUp.hears", { name: model.hears.name })}
        </p>
      )}
      {!online && !allDecided && (
        <OfflineNotice onRetry={onRetryOnline}>
          {t("web.stepUp.offline")}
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
            {t("web.stepUp.recordedRefreshFailed")}
          </Notice>
        </div>
      )}
      {model.status === "withdrawn" && (
        <Notice tone="stale" title={t("web.stepUp.withdrawnTitle")}>
          {t("web.stepUp.withdrawnDetail")}
        </Notice>
      )}
      {children}
      <InboxLink
        href={model.inboxHref}
        phone={phone}
        onNavigate={navigation.onNavigate}
      />
    </Frame>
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
}: {
  refusal?: RuleStepUpRefusal;
  onReload?: () => void;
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
          {refusal.code === "step_up.password_mismatch" && (
            <p>{t("web.stepUp.stillOpen")}</p>
          )}
        </div>
      </Notice>
    </div>
  );
}

export function StepUpPassword({
  value,
  onChange,
}: {
  value: string;
  onChange: (value: string) => void;
}) {
  const t = useTranslations();
  return (
    <AccountPasswordField
      label={t("web.stepUp.passwordLabel")}
      required
      autoComplete="current-password"
      value={value}
      onChange={onChange}
    />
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
