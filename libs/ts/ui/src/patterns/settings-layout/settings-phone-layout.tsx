"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronLeft, ChevronRight } from "lucide-react";
import {
  type MouseEvent,
  type ReactNode,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { Icon } from "../../icon";
import { InlineOverflow } from "../../styles/inline-overflow";
import { partClassName } from "../../styles/part-class-name";
import styles from "./settings-layout.module.css";

export type SettingsPhonePage = {
  title: string;
  children?: ReactNode;
  renderChildren?: (closePage: CloseSettingsPage) => ReactNode;
};

type OpenSettingsPage = (id: string, event: MouseEvent<HTMLElement>) => void;
type CloseSettingsPage = (event?: MouseEvent<HTMLElement>) => void;

export type SettingsPhoneLayoutProps = Omit<PartProps<"div">, "children"> & {
  header?: ReactNode;
  footer?: ReactNode;
  title?: string;
  backLabel: string;
  pages?: Readonly<Record<string, SettingsPhonePage>>;
  children: (openPage: OpenSettingsPage) => ReactNode;
};

type PageVisit = {
  id: string;
  key: number;
  opener: HTMLElement;
  phase: "open" | "closing" | "closed";
  animate: boolean;
};

export function SettingsPhoneLayout({
  header,
  footer,
  title,
  backLabel,
  pages,
  children,
  render,
  className,
  ...props
}: SettingsPhoneLayoutProps) {
  const [visit, setVisit] = useState<PageVisit>();
  const detail = useRef<HTMLElement>(null);
  const backButton = useRef<HTMLButtonElement>(null);
  const titleId = useId();
  const page = visit ? pages?.[visit.id] : undefined;
  const active = Boolean(visit && visit.phase !== "closed" && page);

  useLayoutEffect(() => {
    if (active) {
      backButton.current?.focus({ preventScroll: true });
    } else {
      visit?.opener.focus({ preventScroll: true });
    }
  }, [active, visit]);

  useLayoutEffect(() => {
    if (visit?.phase !== "closing") {
      return;
    }
    const closedVisit: PageVisit = { ...visit, phase: "closed" };
    const transition = detail.current
      ?.getAnimations()
      .find(
        (animation) =>
          "transitionProperty" in animation &&
          animation.transitionProperty === "transform",
      );
    let current = true;
    function finish() {
      if (current) {
        setVisit((previous) => (previous === visit ? closedVisit : previous));
      }
    }
    void (transition?.finished ?? Promise.resolve()).then(finish, finish);
    return () => {
      current = false;
    };
  }, [visit]);

  const openPage: OpenSettingsPage = (id, event) => {
    if (!pages?.[id] || event.defaultPrevented) {
      return;
    }
    const opener = event.currentTarget;
    const animate = event.detail > 0;
    setVisit((previous) => ({
      id,
      key: (previous?.key ?? 0) + 1,
      opener,
      phase: "open",
      animate,
    }));
  };

  function closePage(event?: MouseEvent<HTMLElement>) {
    const animate = event ? event.detail > 0 : true;
    const visitKey = visit?.key;
    setVisit((previous) =>
      previous?.phase === "open" && previous.key === visitKey
        ? { ...previous, phase: animate ? "closing" : "closed", animate }
        : previous,
    );
  }

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.phoneLayout, className),
        children: (
          <>
            <div
              className={styles.phoneViewport}
              data-slot="settings-phone-viewport"
            >
              <div className={styles.phoneIndex} inert={active}>
                {header != null && (
                  <div className={styles.phoneHeader}>{header}</div>
                )}
                <div className={styles.phoneBody}>
                  {title != null && (
                    <InlineOverflow as="h1" className={styles.phoneTitle}>
                      {title}
                    </InlineOverflow>
                  )}
                  {children(openPage)}
                </div>
              </div>
              {active && page && visit && (
                <section
                  aria-labelledby={titleId}
                  className={styles.detail}
                  data-slot="settings-phone-detail"
                  data-open={visit.phase === "open" ? "" : undefined}
                  data-animate={visit.animate ? "" : undefined}
                  ref={detail}
                >
                  <div className={styles.detailHeader}>
                    <button
                      className={styles.back}
                      onClick={closePage}
                      ref={backButton}
                      type="button"
                    >
                      <Icon icon={ChevronLeft} className={styles.backIcon} />
                      <span>{backLabel}</span>
                    </button>
                    <h1 className={styles.detailTitle} id={titleId}>
                      {page.title}
                    </h1>
                  </div>
                  <div
                    className={styles.phoneBody}
                    key={visit.key}
                    tabIndex={0}
                  >
                    {page.renderChildren
                      ? page.renderChildren(closePage)
                      : page.children}
                  </div>
                </section>
              )}
            </div>
            {footer != null && (
              <div className={styles.phoneFooter} inert={active}>
                {footer}
              </div>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

export type SettingsPhoneRowProps = Omit<
  PartProps<"button">,
  "children" | "value"
> & {
  label: ReactNode;
  summary?: ReactNode;
  value?: ReactNode;
  leading: ReactNode;
};

export function SettingsPhoneRow({
  label,
  summary,
  value,
  leading,
  render,
  className,
  ...props
}: SettingsPhoneRowProps) {
  return renderElement(
    "button",
    mergeProps(
      {
        type: "button",
        className: partClassName(styles.phoneRow, className),
        children: (
          <>
            <span className={styles.rowLeading}>{leading}</span>
            <InlineOverflow
              as="span"
              className={styles.rowLabel}
              scrollFromControl
            >
              <strong>{label}</strong>
              {summary != null && <small>{summary}</small>}
            </InlineOverflow>
            {value != null && (
              <InlineOverflow
                as="span"
                className={styles.rowValue}
                scrollFromControl
              >
                {value}
              </InlineOverflow>
            )}
            <Icon icon={ChevronRight} className={styles.rowChevron} />
          </>
        ),
      },
      props,
    ),
    render,
  );
}
