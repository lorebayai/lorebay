import { Button } from "@lorebay/ui/button";
import { ErrorState } from "@lorebay/ui/error-state";
import { FocusedPage, FocusedPageLead } from "@lorebay/ui/focused-page";
import { Logo } from "@lorebay/ui/logo";
import { PageHeader } from "@lorebay/ui/page-header";
import { Seal } from "@lorebay/ui/seal";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import styles from "./address-state-view.module.css";

const unavailableAddressTitle = "This doesn’t exist or you don’t have access";

export type AddressStateViewProps =
  | {
      state: "unknown" | "no-access";
      outside?: boolean | "decision" | "standalone";
      phone?: boolean;
      backLabel?: string;
      onBack: () => void;
    }
  | {
      state: "error" | "offline";
      outside?: boolean | "decision" | "standalone";
      phone?: boolean;
      onRetry: () => void;
      status?: string;
      detail?: string;
    }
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
  if (props.outside === "standalone") {
    return (
      <main className={styles.standalone}>
        <div className={styles.standaloneViewport}>
          <Logo />
          <div className={styles.standaloneMoment}>
            {"onBack" in props ? (
              <ErrorState
                variant="generic"
                title={unavailableAddressTitle}
                detail={[]}
                home={
                  <Button
                    variant="primary"
                    size="page-action"
                    onClick={props.onBack}
                  >
                    {props.backLabel ?? "Go back"}
                  </Button>
                }
              />
            ) : (
              <ErrorState
                variant={props.state}
                appearance="shell"
                detail={props.detail}
                action={
                  <Button
                    variant="primary"
                    size="page-action"
                    onClick={props.onRetry}
                  >
                    Try again
                  </Button>
                }
              />
            )}
          </div>
        </div>
      </main>
    );
  }

  if ("onBack" in props) {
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
          primaryAction={
            <Button size="lg" variant="primary" onClick={props.onBack}>
              {props.backLabel ?? "Go back"}
            </Button>
          }
          actionLayout="stack"
        />
      );
    }
    return (
      <div className={styles.moment}>
        <ErrorState
          variant="generic"
          title={unavailableAddressTitle}
          detail={[]}
          home={
            <Button variant="primary" size="lg" onClick={props.onBack}>
              {props.backLabel ?? "Go back"}
            </Button>
          }
        />
      </div>
    );
  }
  const detail =
    props.detail ??
    (props.state === "offline" ? "Reconnect to load this page." : undefined);
  const retry = (
    <Button size="lg" variant="primary" onClick={props.onRetry}>
      Try again
    </Button>
  );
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
              : "Lorebay couldn't load this page"}
          </h1>
        }
        brand={<Logo size={decision ? "lg" : undefined} />}
        trust={<Seal pose={props.state} size="moment" />}
        description={
          <FocusedPageLead>
            {detail ?? "Try again in a minute."}
          </FocusedPageLead>
        }
        primaryAction={retry}
        actionLayout="stack"
      />
    );
  }
  return (
    <div className={styles.moment}>
      <ErrorState
        variant={props.state}
        appearance="shell"
        size={props.phone ? "compact" : "full"}
        detail={detail}
        action={retry}
      />
      <VisuallyHidden role="status">{props.status}</VisuallyHidden>
    </div>
  );
}
