import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { EmptyState } from "@lorebay/ui/empty-state";
import { Notice } from "@lorebay/ui/notice";
import { useContext, type ReactNode } from "react";
import { OfflineRetry, ServerAway } from "./offline-retry";
import css from "./state-view.module.css";

export function PageListState({
  title,
  line,
  action,
  actionContent,
  pose = "empty",
}: {
  title: string;
  line: ReactNode;
  action?: { label: ReactNode } & ({ onClick: () => void } | { href: string });
  actionContent?: ReactNode;
  pose?: "empty" | "error";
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

export function OfflineNotice({
  onRetry,
  children,
}: {
  onRetry?: () => void;
  children?: ReactNode;
}) {
  const t = useTranslations();
  const away = useContext(ServerAway);
  return (
    <div className={css.offline}>
      <Notice tone="warning" role="status">
        {children ??
          (away
            ? t("web.shell.stateView.away", { brand: t("brand") })
            : t("web.shell.stateView.offline"))}
      </Notice>
      <OfflineRetry onRetry={onRetry} />
    </div>
  );
}

export function NoListMatches({
  onClear,
  message,
}: {
  onClear?: () => void;
  message?: string;
}) {
  const t = useTranslations();
  return (
    <div className={css.noMatches}>
      <span role="status">{message ?? t("web.shell.stateView.noMatches")}</span>
      {onClear && (
        <Button
          variant="ghost"
          size="sm"
          className={css.clear}
          onClick={onClear}
        >
          {t("web.shell.stateView.clear")}
        </Button>
      )}
    </div>
  );
}
