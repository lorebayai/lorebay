import { Button } from "@lorebay/ui/button";
import { ErrorState } from "@lorebay/ui/error-state";
import { FocusedPage, FocusedPageLead } from "@lorebay/ui/focused-page";
import { Logo } from "@lorebay/ui/logo";
import { PageHeader } from "@lorebay/ui/page-header";
import { Seal } from "@lorebay/ui/seal";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useTranslations } from "#translator";
import { followRouteLink } from "../route-navigation";
import styles from "./address-state-view.module.css";

export type AddressStateViewProps =
  | {
      state: "unknown" | "no-access";
      outside?: boolean | "decision" | "standalone";
      phone?: boolean;
      headingLevel?: 1 | 2;
      backLabel?: string;
      onBack?: () => void;
      backHref?: string;
      onNavigate?: (href: string) => void;
      /** What happened, under the title of a page outside the app frame. */
      note?: string;
    }
  | ({
      state: "error" | "offline";
      outside?: boolean | "decision" | "standalone";
      phone?: boolean;
      headingLevel?: 1 | 2;
      status?: string;
      title?: string;
      detail?: string;
    } & (
      | { onRetry: () => void; retryHref?: never }
      | { onRetry?: never; retryHref: string }
    ))
  | { state: "loading" };

function AddressLoading() {
  const t = useTranslations();
  return (
    <div
      className={[styles.loading, styles.pageStart].join(" ")}
      aria-busy="true"
      role="status"
    >
      <PageHeader
        title={
          <>
            <VisuallyHidden>
              {t("web.shell.addressState.loading")}
            </VisuallyHidden>
            <Skeleton aria-hidden="true" className={styles.loadingTitle} />
          </>
        }
      />
      <div className={styles.loadingLines} aria-hidden="true">
        {[88, 94, 72, 80].map((width) => (
          <Skeleton key={width} style={{ inlineSize: `${String(width)}%` }} />
        ))}
      </div>
    </div>
  );
}

export function AddressStateView(props: AddressStateViewProps) {
  const t = useTranslations();
  if (props.state === "loading") return <AddressLoading />;
  const unavailable = !("onRetry" in props || "retryHref" in props);
  const back = (size: "lg" | "page-action") => {
    if (!unavailable || !(props.backHref || props.onBack)) return;
    const { backHref, onBack, onNavigate } = props;
    return (
      <Button
        variant="primary"
        size={size}
        render={backHref ? <a href={backHref} /> : undefined}
        onClick={(event) => {
          if (backHref) followRouteLink(event, backHref, onNavigate);
          else onBack?.();
        }}
      >
        {props.backLabel ?? t("web.shell.addressState.goBack")}
      </Button>
    );
  };
  const retry = (size: "lg" | "page-action") => {
    if (unavailable) return;
    return (
      <Button
        size={size}
        variant="primary"
        className={
          props.outside === "standalone" && props.retryHref
            ? styles.standaloneRetry
            : undefined
        }
        render={props.retryHref ? <a href={props.retryHref} /> : undefined}
        onClick={props.onRetry}
      >
        {t("web.shell.addressState.tryAgain")}
      </Button>
    );
  };
  const unavailableTitle = t("web.shell.addressState.unavailableTitle");
  const offlineTitle = t("web.shell.addressState.offlineTitle");
  const errorTitle = t("web.shell.addressState.errorTitle", {
    brand: t("brand"),
  });
  if (props.outside === "standalone") {
    return (
      <FocusedPage
        fullScreen
        align="center"
        brand={<Logo />}
        trust={
          <Seal pose={unavailable ? "not-found" : props.state} size="moment" />
        }
        title={
          <h1>
            {unavailable
              ? unavailableTitle
              : (props.title ??
                (props.state === "offline" ? offlineTitle : errorTitle))}
          </h1>
        }
        description={
          !unavailable && props.detail ? (
            <FocusedPageLead>{props.detail}</FocusedPageLead>
          ) : undefined
        }
        primaryAction={unavailable ? back("page-action") : retry("page-action")}
        actionLayout="stack"
      />
    );
  }

  if (unavailable) {
    if (props.outside) {
      return (
        <FocusedPage
          fullScreen
          align="center"
          appearance={props.outside === "decision" ? "decision" : undefined}
          title={<h1>{unavailableTitle}</h1>}
          brand={
            <Logo size={props.outside === "decision" ? "lg" : undefined} />
          }
          trust={<Seal pose="not-found" size="moment" />}
          description={
            props.note && <FocusedPageLead>{props.note}</FocusedPageLead>
          }
          primaryAction={back("lg")}
          actionLayout="stack"
        />
      );
    }
    return (
      <div className={styles.moment}>
        <ErrorState
          variant="generic"
          headingLevel={props.headingLevel}
          title={unavailableTitle}
          detail={[]}
          home={back("lg")}
        />
      </div>
    );
  }
  const detail =
    props.detail ??
    (props.state === "offline"
      ? t("web.shell.addressState.offlineDetail")
      : undefined);
  if (props.outside) {
    const decision = props.outside === "decision";
    return (
      <FocusedPage
        fullScreen
        align="center"
        appearance={decision ? "decision" : undefined}
        title={<h1>{props.state === "offline" ? offlineTitle : errorTitle}</h1>}
        brand={<Logo size={decision ? "lg" : undefined} />}
        trust={<Seal pose={props.state} size="moment" />}
        description={
          <FocusedPageLead>
            {detail ?? t("web.shell.addressState.tryLater")}
          </FocusedPageLead>
        }
        primaryAction={retry("lg")}
        actionLayout="stack"
      />
    );
  }
  return (
    <div className={styles.moment}>
      <ErrorState
        variant={props.state}
        headingLevel={props.headingLevel}
        appearance="shell"
        size={props.phone ? "compact" : "full"}
        title={
          props.title ?? (props.state === "offline" ? offlineTitle : errorTitle)
        }
        detail={
          detail ??
          (props.state === "error"
            ? t("web.shell.addressState.errorDetail")
            : undefined)
        }
        action={retry("lg")}
      />
      <VisuallyHidden role="status">{props.status}</VisuallyHidden>
    </div>
  );
}
