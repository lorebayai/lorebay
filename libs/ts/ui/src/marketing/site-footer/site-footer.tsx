"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { cloneElement, type ReactElement, type ReactNode } from "react";
import { Logo } from "../../brand/logo";
import { nativeFocusOriginProps } from "../../styles/focus-origin";
import { partClassName } from "../../styles/part-class-name";
import styles from "./site-footer.module.css";

export type SiteFooterProps = Omit<PartProps<"footer">, "children"> & {
  home: ReactElement;
  tagline?: ReactNode;
  legal?: ReactNode;
  children?: ReactNode;
};

export function SiteFooter({
  home,
  tagline,
  legal,
  children,
  render,
  className,
  ...props
}: SiteFooterProps) {
  const hasTagline = tagline != null && typeof tagline !== "boolean";
  const hasLegal = legal != null && typeof legal !== "boolean";
  const hasGroups = children != null && typeof children !== "boolean";
  const own = {
    className: partClassName(styles.footer, className),
    children: (
      <div className={styles.inner}>
        <div className={styles.body}>
          <div className={styles.brand}>
            <span className={styles.home}>
              {cloneElement(home, undefined, <Logo />)}
            </span>
            {hasTagline && <div className={styles.tagline}>{tagline}</div>}
          </div>
          {hasGroups && <div className={styles.groups}>{children}</div>}
        </div>
        {hasLegal && <div className={styles.legal}>{legal}</div>}
      </div>
    ),
  };

  return renderElement("footer", mergeProps(own, props), render);
}

export type SiteFooterGroupProps = Omit<
  PartProps<"div">,
  "title" | "children"
> & {
  title: string;
  children: ReactNode;
};

export function SiteFooterGroup({
  title,
  children,
  render,
  className,
  ...props
}: SiteFooterGroupProps) {
  const own = {
    className: partClassName(styles.group, className),
    children: (
      <>
        <h2 className={styles.title}>{title}</h2>
        <ul role="list" className={styles.links}>
          {children}
        </ul>
      </>
    ),
  };

  return renderElement("div", mergeProps(own, props), render);
}

export type SiteFooterLinkProps = Omit<PartProps<"a">, "children"> & {
  children: string;
};

export function SiteFooterLink({
  children,
  render,
  className,
  ...props
}: SiteFooterLinkProps) {
  const own = {
    ...nativeFocusOriginProps,
    className: partClassName(styles.link, className),
    children,
  };

  return <li>{renderElement("a", mergeProps(own, props), render)}</li>;
}
