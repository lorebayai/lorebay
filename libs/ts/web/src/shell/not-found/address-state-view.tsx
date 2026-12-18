import { Button } from "@lorebay/ui/button";
import { ErrorState } from "@lorebay/ui/error-state";
import { FocusedPage, FocusedPageLead } from "@lorebay/ui/focused-page";
import { Logo } from "@lorebay/ui/logo";
import { PageHeader } from "@lorebay/ui/page-header";
import { Seal } from "@lorebay/ui/seal";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { followRouteLink } from "../route-navigation";
import styles from "./address-state-view.module.css";

const unavailableAddressTitle = "This doesn’t exist or you don’t have access";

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
  return (
    <div
      className={[styles.loading, styles.pageStart].join(" ")}
      aria-busy="true"
      role="status"
    >
      <PageHeader
        title={
          <>
            <VisuallyHidden>Loading the page…</VisuallyHidden>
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
        {props.backLabel ?? "Go back"}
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
        Try again
      </Button>
    );
  };
  if (props.outside === "standalone") {
    return (
      <main className={styles.standalone}>
        <div className={styles.standaloneViewport}>
          <Logo />
          <div className={styles.standaloneMoment}>
            {unavailable ? (
              <ErrorState
                variant="generic"
                title={unavailableAddressTitle}
                detail={[]}
                home={back("page-action")}
              />
            ) : (
              <ErrorState
                variant={props.state}
                appearance="shell"
                title={props.title}
                detail={props.detail}
                action={retry("page-action")}
              />
            )}
          </div>
        </div>
      </main>
    );
  }

  if (unavailable) {
    if (props.outside) {
      return (
        <FocusedPage
          fullScreen
          appearance={props.outside === "decision" ? "decision" : undefined}
          title={<h1>{unavailableAddressTitle}</h1>}
          brand={
            <Logo size={props.outside === "decision" ? "lg" : undefined} />
          }
          trust={<Seal pose="not-found" size="moment" />}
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
          title={unavailableAddressTitle}
          detail={[]}
          home={back("lg")}
        />
      </div>
    );
  }
  const detail =
    props.detail ??
    (props.state === "offline" ? "Reconnect to load this page." : undefined);
  if (props.outside) {
    const decision = props.outside === "decision";
    return (
      <FocusedPage
        fullScreen
        appearance={decision ? "decision" : undefined}
        title={
          <h1>
            {props.state === "offline"
              ? "You’re offline"
              : "Lorebay couldn’t load this page"}
          </h1>
        }
        brand={<Logo size={decision ? "lg" : undefined} />}
        trust={<Seal pose={props.state} size="moment" />}
        description={
          <FocusedPageLead>
            {detail ?? "Try again in a minute."}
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
          props.title ??
          (props.state === "offline"
            ? "You’re offline"
            : "Lorebay couldn’t load this page")
        }
        detail={
          detail ??
          (props.state === "error"
            ? "It’s on our side, and nothing you did is lost. Try again in a minute."
            : undefined)
        }
        action={retry("lg")}
      />
      <VisuallyHidden role="status">{props.status}</VisuallyHidden>
    </div>
  );
}
