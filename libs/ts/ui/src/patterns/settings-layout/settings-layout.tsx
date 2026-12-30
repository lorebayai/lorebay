"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { type LucideIcon } from "lucide-react";
import { useId, type ReactNode } from "react";
import { Icon } from "../../icon";
import { InlineOverflow } from "../../styles/inline-overflow";
import { partClassName } from "../../styles/part-class-name";
import styles from "./settings-layout.module.css";

type LayoutProps = Omit<PartProps<"div">, "title" | "children"> & {
  title: string;
  width?: "narrow" | "list";
  count?: number;
  description?: ReactNode;
  children: ReactNode;
} & (
    | {
        composition?: "standalone";
        settingsTitle?: string;
        description?: ReactNode;
        sidebar: ReactNode;
        phone: ReactNode;
      }
    | {
        composition: "shell" | "organization";
        compact: boolean;
        back?: ReactNode;
        headerAction?: ReactNode;
        hideHeading?: boolean;
      }
  );

export type SettingsLayoutProps = LayoutProps;

export function SettingsLayout(props: SettingsLayoutProps) {
  if ("compact" in props) return <ShellSettingsLayout {...props} />;
  const standalone = { ...props };
  delete standalone.settingsTitle;
  return <StandaloneSettingsLayout {...standalone} />;
}

function StandaloneSettingsLayout({
  composition,
  title,
  width,
  count,
  description,
  sidebar,
  phone,
  children,
  render,
  className,
  ...props
}: Omit<
  Extract<LayoutProps, { composition?: "standalone" }>,
  "settingsTitle"
>) {
  const titleId = useId();
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.layout, className),
        "data-composition": composition,
        "data-width": width,
        children: (
          <>
            <div className={styles.desktop}>
              <div className={styles.sidebar}>{sidebar}</div>
              <section className={styles.panel} aria-labelledby={titleId}>
                <div className={styles.page}>
                  <h1 id={titleId} className={styles.title}>
                    {title}
                    {count !== undefined && (
                      <>
                        {" "}
                        <span className={styles.count}>{count}</span>
                      </>
                    )}
                  </h1>
                  {description != null && (
                    <div className={styles.description}>{description}</div>
                  )}
                  {children}
                </div>
              </section>
            </div>
            <div className={styles.phone}>{phone}</div>
          </>
        ),
      },
      props,
    ),
    render,
  );
}

function ShellSettingsLayout({
  composition,
  compact,
  title,
  width,
  count,
  back,
  description,
  headerAction,
  hideHeading,
  children,
  render,
  className,
  ...props
}: Extract<LayoutProps, { composition: "shell" | "organization" }>) {
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.shell, className),
        "data-composition": composition,
        "data-page-column": width === "list" ? undefined : "settings",
        "data-width": width,
        "data-compact": compact ? "" : undefined,
        "data-hide-heading": hideHeading ? "" : undefined,
        children: (
          <div className={styles.shellBody}>
            {!hideHeading && (
              <header
                className={styles.shellHeading}
                data-phone-header={compact ? "" : undefined}
              >
                {compact && back != null && (
                  <div className={styles.shellBack}>{back}</div>
                )}
                <InlineOverflow as="h1" className={styles.shellTitle}>
                  {title}
                  {count !== undefined && (
                    <>
                      {" "}
                      <span className={styles.count}>{count}</span>
                    </>
                  )}
                </InlineOverflow>
                {headerAction && (
                  <div className={styles.shellAction}>{headerAction}</div>
                )}
              </header>
            )}
            {!hideHeading && description != null && (
              <div className={styles.description}>{description}</div>
            )}
            {children}
          </div>
        ),
      },
      props,
    ),
    render,
  );
}

export type SettingsLayoutNoteProps = Omit<PartProps<"p">, "children"> & {
  icon: LucideIcon;
  children: ReactNode;
};

export function SettingsLayoutNote({
  icon,
  children,
  render,
  className,
  ...props
}: SettingsLayoutNoteProps) {
  return renderElement(
    "p",
    mergeProps(
      {
        className: partClassName(styles.note, className),
        children: (
          <>
            <Icon icon={icon} className={styles.noteIcon} />
            <span>{children}</span>
          </>
        ),
      },
      props,
    ),
    render,
  );
}
