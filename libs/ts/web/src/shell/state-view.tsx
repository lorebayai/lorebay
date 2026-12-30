import { useTranslations } from "#translator";
import { Banner } from "@lorebay/ui/banner";
import { Button } from "@lorebay/ui/button";
import { EmptyState } from "@lorebay/ui/empty-state";
import { FocusedPage, FocusedPageLead } from "@lorebay/ui/focused-page";
import { Logo } from "@lorebay/ui/logo";
import { Notice } from "@lorebay/ui/notice";
import type { ReactNode } from "react";
import { OfflineRetry, OfflineWords } from "./offline-retry";
import css from "./state-view.module.css";

export function PageListState({
  title,
  line,
  action,
  actionContent,
  pose = "empty",
}: {
  title: ReactNode;
  line: ReactNode;
  action?: { label: ReactNode } & ({ onClick: () => void } | { href: string });
  actionContent?: ReactNode;
  pose?: "empty" | "error" | "approved" | "not-found";
}) {
  return (
    <EmptyState
      role={pose === "error" ? "alert" : undefined}
      reason="seal"
      sealPose={pose}
      title={title}
      description={line}
      action={
        actionContent ??
        (action && (
          <Button
            variant="primary"
            size="lg"
            render={"href" in action ? <a href={action.href} /> : undefined}
            onClick={"onClick" in action ? action.onClick : undefined}
          >
            {action.label}
          </Button>
        ))
      }
    />
  );
}

export function DeletedBanner({ name }: { name: string }) {
  const t = useTranslations();
  return (
    <Banner
      tone="neutral"
      titleElement="span"
      title={t.rich("web.shell.stateView.deleted", {
        name,
        v: (value) => <bdi>{value}</bdi>,
      })}
      data-deleted-notice=""
    />
  );
}

export function OfflineNotice({
  onRetry,
  children,
}: {
  onRetry?: () => void;
  children?: ReactNode;
}) {
  return (
    <div className={css.offline}>
      <Notice tone="warning" role="status">
        {children ?? <OfflineWords />}
      </Notice>
      <OfflineRetry onRetry={onRetry} />
    </div>
  );
}

export function SignOutFailedNotice({
  onRetry,
  onDismiss,
}: {
  onRetry: () => void;
  onDismiss: () => void;
}) {
  const t = useTranslations();
  return (
    <div className={css.offline}>
      <Notice tone="warning" role="alert">
        {t("web.shell.stateView.signOutFailed")}
      </Notice>
      <div className={css.actions}>
        <Button
          className={css.offlineRetry}
          variant="secondary"
          size="sm"
          onClick={onRetry}
        >
          {t("web.shell.stateView.tryAgain")}
        </Button>
        <Button
          className={css.offlineRetry}
          variant="ghost"
          size="sm"
          onClick={onDismiss}
        >
          {t("web.shell.stateView.dismiss")}
        </Button>
      </div>
    </div>
  );
}

export function SignedOutDraft({ href }: { href: string }) {
  const t = useTranslations();
  const title = t("web.shell.stateView.draftSignedOut");
  return (
    <FocusedPage
      fullScreen
      brand={<Logo size="lg" />}
      title={<h1>{title}</h1>}
      status={title}
      description={
        <FocusedPageLead>{t("web.shell.stateView.draftHeld")}</FocusedPageLead>
      }
      actionLayout="stack"
      primaryAction={
        <Button
          variant="primary"
          size="lg"
          render={<a href={href} target="_blank" rel="noopener" />}
        >
          {t("web.shell.stateView.draftSignIn")}
        </Button>
      }
    />
  );
}

export function NoListMatches({
  onClear,
  action,
  message,
}: {
  onClear?: () => void;
  action?: ReactNode;
  message?: string;
}) {
  const t = useTranslations();
  return (
    <div className={css.noMatches}>
      <span role="status" dir="auto">
        {message ?? t("web.shell.stateView.noMatches")}
      </span>
      {(onClear || action) && (
        <div className={css.noMatchesActions}>
          {onClear && (
            <Button variant="ghost" size="sm" onClick={onClear}>
              {t("web.shell.stateView.clear")}
            </Button>
          )}
          {action}
        </div>
      )}
    </div>
  );
}
