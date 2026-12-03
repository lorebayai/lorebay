"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useId, type ReactNode } from "react";
import { partClassName } from "../../styles/part-class-name";
import styles from "./settings-section.module.css";

export type SettingsSectionProps = Omit<PartProps<"section">, "title"> & {
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
};

export function SettingsSection({
  title,
  description,
  actions,
  children,
  render,
  className,
  ...props
}: SettingsSectionProps) {
  const headingId = useId();
  const own = {
    className: partClassName(styles.section, className),
    "aria-labelledby": headingId,
    children: (
      <>
        <header className={styles.header}>
          <div className={styles.text}>
            <h2 className={styles.title} id={headingId}>
              {title}
            </h2>
            {description != null && (
              <div className={styles.description}>{description}</div>
            )}
          </div>
          {actions != null && <div className={styles.actions}>{actions}</div>}
        </header>
        {children}
      </>
    ),
  };

  return renderElement("section", mergeProps(own, props), render);
}
