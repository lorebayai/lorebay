"use client";

import { useTranslations } from "#translator";
import { ChevronRight, X, type LucideIcon } from "lucide-react";
import { createPortal } from "react-dom";
import { useId, type ComponentPropsWithRef, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import { Tag } from "../../primitives/tag";
import { cx } from "../../styles/cx";
import { InlineOverflow } from "../../styles/inline-overflow";
import { Figure, type FigureProps, type FigureState } from "../figure";
import {
  WidgetFrameMenu,
  type WidgetFrameMenuProps,
} from "./widget-frame-menu";
import styles from "./widget-frame.module.css";

export type WidgetFrameDesktopSize = "S" | "M" | "L";
export type WidgetFrameSize = WidgetFrameDesktopSize | "phone";

export type WidgetFrameState =
  | Exclude<FigureState, { kind: "empty" }>
  | (Extract<FigureState, { kind: "empty" }> & { content?: ReactNode });

export interface WidgetFrameScope {
  id: string;
  label: string;
  onClear: (id: string) => void;
  clearLabel?: string;
}

export type WidgetFrameSeeAll = { label: string } & (
  { href: string; onClick?: never } | { onClick: () => void; href?: never }
);

export type WidgetFrameProps = Omit<
  ComponentPropsWithRef<"section">,
  "title" | "className" | "children"
> & {
  className?: string;
  children?: ReactNode;
  title: string;
  icon?: LucideIcon;
  size?: WidgetFrameSize;
  state?: WidgetFrameState;
  headingLevel?: 2 | 3 | 4 | 5 | 6;
  headingBefore?: ReactNode;
  headerActions?: ReactNode;
  onTitleOpen?: () => void;
  cardClassName?: string;
  scope?: readonly WidgetFrameScope[];
  menu?: WidgetFrameMenuProps;
  plainHeading?: boolean;
  optionsTarget?: HTMLElement | null;
  seeAll?: WidgetFrameSeeAll;
  footer?: ReactNode;
  loadingPlaceholder?: ReactNode;
  /** Copy for the loading, failed, empty and stale states. */
  stateLabels?: FigureProps["labels"];
};

export function WidgetFrame({
  title,
  icon,
  size,
  state = { kind: "ready" },
  headingLevel = 3,
  headingBefore,
  headerActions,
  onTitleOpen,
  cardClassName,
  className,
  scope,
  menu,
  plainHeading,
  optionsTarget,
  seeAll,
  footer,
  loadingPlaceholder,
  stateLabels,
  children,
  ...props
}: WidgetFrameProps) {
  const t = useTranslations();
  const titleId = useId();
  const Heading = `h${String(headingLevel)}` as `h${typeof headingLevel}`;
  const isPhone = size === "phone";
  const body = (content: ReactNode) => (
    <div className={styles.body}>
      {content}
      {footer}
      {seeAll && (
        <Button
          className={styles.seeAll}
          variant="ghost"
          size="sm"
          onClick={seeAll.onClick}
          render={seeAll.href ? <a href={seeAll.href} /> : undefined}
        >
          {seeAll.label}
          <Icon icon={ChevronRight} className={styles.smallIcon} />
        </Button>
      )}
    </div>
  );
  const options = menu && (
    <WidgetFrameMenu
      title={title}
      size={isPhone && optionsTarget === undefined ? "phone" : "M"}
      config={menu}
    />
  );
  const customEmpty = state.kind === "empty" ? state.content : undefined;

  return (
    <section
      {...props}
      className={cx(styles.frame, className)}
      data-size={isPhone ? "phone" : undefined}
      data-state={state.kind}
      aria-labelledby={
        props["aria-labelledby"] ?? (props["aria-label"] ? undefined : titleId)
      }
    >
      <Card className={cx(styles.card, cardClassName)}>
        <header
          className={styles.header}
          data-plain={plainHeading || undefined}
        >
          <div className={styles.heading}>
            {icon && !plainHeading && (
              <Icon icon={icon} className={styles.headIcon} />
            )}
            {headingBefore}
            <Heading id={titleId} tabIndex={-1}>
              {onTitleOpen && plainHeading ? (
                <button
                  type="button"
                  className={styles.plainTitleAction}
                  onClick={onTitleOpen}
                >
                  {title}
                  <Icon icon={ChevronRight} className={styles.smallIcon} />
                </button>
              ) : onTitleOpen ? (
                <Button
                  className={styles.titleAction}
                  variant="ghost"
                  size="sm"
                  trailingIcon={ChevronRight}
                  onClick={onTitleOpen}
                >
                  {title}
                </Button>
              ) : (
                <InlineOverflow as="span" className={styles.titleText}>
                  {title}
                </InlineOverflow>
              )}
            </Heading>
          </div>
          {(scope?.length ||
            (optionsTarget === undefined && options) ||
            headerActions) && (
            <div className={styles.headerActions}>
              {scope?.map(({ id, label, onClear, clearLabel }) => (
                <span key={id} className={styles.scope}>
                  <Tag
                    variant="plain"
                    className={styles.scopeLabel}
                    title={label}
                  >
                    {label}
                  </Tag>
                  <IconButton
                    className={styles.clearScope}
                    size="sm"
                    icon={X}
                    label={
                      clearLabel ??
                      t("ui.patterns.widgetFrame.clearScope", {
                        label: `\u2068${label}\u2069`,
                      })
                    }
                    onClick={(event) => {
                      if (event.detail === 0) {
                        event.currentTarget.ownerDocument
                          .getElementById(titleId)
                          ?.focus({ preventScroll: true });
                      }
                      onClear(id);
                    }}
                  />
                </span>
              ))}
              {headerActions}
              {optionsTarget === undefined && options}
            </div>
          )}
        </header>
        {optionsTarget && options && createPortal(options, optionsTarget)}
        <div className={styles.content}>
          {state.kind === "loading" && loadingPlaceholder != null && (
            <div className={styles.loadingPlaceholder} inert aria-hidden="true">
              {body(loadingPlaceholder)}
            </div>
          )}
          {customEmpty != null ? (
            <div className={styles.emptyContent}>{customEmpty}</div>
          ) : (
            <Figure
              className={styles.figure}
              render={<div />}
              role="group"
              title={title}
              name={title}
              state={state}
              labels={stateLabels}
              data-words-only={
                (state.kind === "empty" && state.illustration === false) ||
                undefined
              }
            >
              {state.kind === "stale" ? children : body(children)}
            </Figure>
          )}
        </div>
      </Card>
    </section>
  );
}
