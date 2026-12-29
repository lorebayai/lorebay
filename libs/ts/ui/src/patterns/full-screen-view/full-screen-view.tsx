import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useState, type ReactNode } from "react";
import { Dialog, DialogContent } from "../../primitives/dialog";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { partClassName } from "../../styles/part-class-name";
import styles from "./full-screen-view.module.css";

export type FullScreenViewProps = Omit<
  PartProps<"main">,
  "children" | "title"
> & {
  title: string;
  closeAction?: ReactNode;
  customHeader?: boolean;
  children: ReactNode;
  actions?: ReactNode;
  actionLayout?: "paired" | "stack";
  active?: boolean;
  onDismiss?: () => void;
  finalFocus?: () => HTMLElement | null | undefined;
  /** Announce secondary action feedback without making the content live. */
  status?: string;
};

export function FullScreenView({
  title,
  closeAction,
  customHeader,
  children,
  actions,
  actionLayout = "paired",
  active,
  onDismiss,
  finalFocus,
  status,
  render,
  className,
  ...props
}: FullScreenViewProps) {
  const expanded = active !== false;
  const [bound, setBound] = useState(active === true);
  if (active && !bound) setBound(true);
  const view = renderElement(
    active === undefined ? "main" : "div",
    mergeProps(
      {
        className: partClassName(styles.view, className),
        "data-inline-view": !expanded || undefined,
        "data-custom-header": customHeader || undefined,
        children: (
          <>
            {expanded && !customHeader && (
              <header className={styles.header}>
                {closeAction && (
                  <div className={styles.close}>{closeAction}</div>
                )}
                <h1 className={styles.title} dir="auto">
                  {title}
                </h1>
              </header>
            )}
            <div
              className={styles.content}
              role={expanded ? "region" : undefined}
              aria-label={expanded ? title : undefined}
              tabIndex={expanded ? 0 : undefined}
            >
              {children}
            </div>
            {expanded && actions && (
              <footer className={styles.footer} data-variant={actionLayout}>
                {actions}
              </footer>
            )}
            {expanded && (
              <VisuallyHidden role="status">{status}</VisuallyHidden>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
  if (active === undefined) return view;
  return (
    <Dialog
      open={active}
      presentation="dialog"
      onOpenChange={(open) => {
        if (!open) onDismiss?.();
      }}
      onOpenChangeComplete={(open) => {
        if (!open) finalFocus?.()?.focus({ preventScroll: true });
      }}
    >
      <DialogContent
        className={styles.expansion}
        initialFocus="content"
        inline
        keepMounted
        finalFocus={finalFocus}
        render={(part) => (
          <div
            {...part}
            {...(!bound && { ref: undefined })}
            hidden={undefined}
            role={active ? "dialog" : undefined}
            tabIndex={active ? -1 : undefined}
            aria-label={active ? title : undefined}
            aria-labelledby={undefined}
            aria-modal={active || undefined}
            data-inline-view={!active || undefined}
          />
        )}
      >
        {view}
      </DialogContent>
    </Dialog>
  );
}
