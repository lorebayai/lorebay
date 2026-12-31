import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { CloudOff } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslations } from "#translator";
import { Seal, type SealPose } from "../../brand/seal";
import { Spot } from "../../brand/spots";
import { Icon } from "../../icon";
import { partClassName } from "../../styles/part-class-name";
import { StatePanel } from "../empty-state/state-panel";
import styles from "./error-state.module.css";
import { PrivacyActions } from "./privacy-actions";

type RootProps = Omit<PartProps<"div">, "children" | "title">;
type HeadingLevel = 1 | 2 | 3;

type KindErrorStateProps = Omit<PartProps<"div">, "title"> & {
  variant?: never;
  kind: "not-found" | "error" | "no-access";
  title: ReactNode;
  description: ReactNode;
  action?: ReactNode;
  placement?: "page" | "inline";
  /** Compact seal for empty app lists. */
  size?: "list";
  headingLevel?: HeadingLevel;
};

type WidgetErrorStateProps = RootProps & {
  variant?: "widget";
  kind?: never;
  title: ReactNode;
  action?: ReactNode;
};

type GenericErrorStateProps = RootProps & {
  variant: "generic";
  kind?: never;
  title?: string;
  /** One paragraph each. */
  detail?: readonly ReactNode[];
  account?: string;
  /** The identity line, given the signed-in account. */
  accountLabel?: (account: string) => ReactNode;
  switchAccount?: ReactNode;
  back?: ReactNode;
  home?: ReactNode;
  headingLevel?: HeadingLevel;
  appearance?: "card" | "shell";
};

type FullErrorStateProps = RootProps & {
  kind?: never;
  headingLevel?: HeadingLevel;
  /** Use compact spacing inside the phone app shell. */
  size?: "full" | "compact";
  appearance?: "card" | "shell";
} & (
    | { variant: "loading"; title: string }
    | {
        variant: "offline" | "error";
        title?: string;
        detail?: ReactNode;
        action?: ReactNode;
      }
  );

export type ErrorStateProps =
  | KindErrorStateProps
  | WidgetErrorStateProps
  | GenericErrorStateProps
  | FullErrorStateProps;

const headings = { 1: "h1", 2: "h2", 3: "h3" } as const;

function KindErrorState({
  kind,
  placement = "page",
  headingLevel = placement === "page" ? 1 : 3,
  size,
  ...props
}: KindErrorStateProps) {
  return (
    <StatePanel
      {...props}
      placement={placement}
      headingLevel={headingLevel}
      titleSize={placement === "page" && size !== "list" ? "lg" : undefined}
      picture={
        placement === "page" ? (
          <Seal
            pose={kind}
            size={size === "list" ? "empty" : "moment"}
            className={styles.picture}
          />
        ) : (
          <Spot name="error" size="lg" />
        )
      }
    />
  );
}

function WidgetErrorState({
  variant = "widget",
  title,
  action,
  className,
  render,
  ...props
}: WidgetErrorStateProps) {
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.widget, className),
        "data-variant": variant,
        children: (
          <>
            <div className={styles.message} role="alert">
              <Icon className={styles.mark} icon={CloudOff} />
              <span>{title}</span>
            </div>
            {action && <div className={styles.retry}>{action}</div>}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

type PageProps = RootProps & {
  variant: "generic" | "loading" | "offline" | "error";
  pose: SealPose;
  title: string;
  headingLevel?: HeadingLevel;
  size?: "full" | "compact";
  appearance?: "card" | "shell";
  detail?: ReactNode;
  actions?: ReactNode;
};

function ErrorPage({
  variant,
  pose,
  title,
  headingLevel = 1,
  size = "full",
  appearance = "card",
  detail,
  actions,
  className,
  render,
  ...props
}: PageProps) {
  const Heading = headings[headingLevel];
  const loading = variant === "loading";
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.page, className),
        "data-variant": variant,
        "data-size": size,
        "data-appearance": appearance,
        role: loading ? "status" : undefined,
        "aria-label": loading ? title : undefined,
        children: (
          <>
            <Seal
              pose={pose}
              size={appearance === "card" ? "moment" : "empty"}
              className={styles.seal}
            />
            {title ? <Heading className={styles.title}>{title}</Heading> : null}
            {detail}
            {actions}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

function GenericErrorPage(props: GenericErrorStateProps) {
  const t = useTranslations();
  const {
    title = t("ui.patterns.errorState.genericTitle"),
    detail = [
      t("ui.patterns.errorState.genericWhy"),
      t("ui.patterns.errorState.genericCheck"),
    ],
    account,
    accountLabel = (name: string) =>
      t.rich("ui.patterns.errorState.signedInAs", {
        account: name,
        v: (value) => <bdi>{value}</bdi>,
      }),
    switchAccount,
    back,
    home,
    ...page
  } = props;
  return (
    <ErrorPage
      {...page}
      pose="not-found"
      title={title}
      detail={
        <>
          {detail.map((paragraph, index) => (
            <p key={index} className={styles.detail}>
              {paragraph}
            </p>
          ))}
          {account && (
            <p className={styles.identity}>
              {accountLabel(account)}
              {switchAccount && <> · {switchAccount}</>}
            </p>
          )}
        </>
      }
      actions={(back || home) && <PrivacyActions back={back} home={home} />}
    />
  );
}

function ReachErrorPage(
  props: Extract<FullErrorStateProps, { variant: "offline" | "error" }>,
) {
  const t = useTranslations();
  const brand = t("brand");
  const copy =
    props.variant === "offline"
      ? {
          title: t("ui.patterns.errorState.offlineTitle"),
          detail: t("ui.patterns.errorState.offlineDetail", { brand }),
        }
      : {
          title: t("ui.patterns.errorState.errorTitle", { brand }),
          detail: t("ui.patterns.errorState.errorDetail"),
        };
  const { action, title = copy.title, detail = copy.detail, ...page } = props;
  return (
    <ErrorPage
      {...page}
      pose={page.variant}
      actions={action && <div className={styles.actions}>{action}</div>}
      title={title}
      detail={<p className={styles.detail}>{detail}</p>}
    />
  );
}

export function ErrorState(props: ErrorStateProps) {
  if (props.kind !== undefined) return <KindErrorState {...props} />;
  switch (props.variant) {
    case "generic":
      return <GenericErrorPage {...props} />;
    case "loading":
      return <ErrorPage {...props} pose="loading" />;
    case "offline":
    case "error":
      return <ReachErrorPage {...props} />;
    default:
      return <WidgetErrorState {...props} />;
  }
}
