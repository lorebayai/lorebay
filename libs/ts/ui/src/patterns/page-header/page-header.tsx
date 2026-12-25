import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Toggle, ToggleGroup } from "@ui-sdk/react/toggle";
import type { ReactNode } from "react";
import { useTranslations } from "#translator";
import { Delayed } from "../../primitives/delayed";
import { Skeleton } from "../../primitives/skeleton";
import { partClassName } from "../../styles/part-class-name";
import { InlineOverflow } from "../../styles/inline-overflow";
import styles from "./page-header.module.css";

export type PageHeaderProps = Omit<PartProps<"header">, "title"> & {
  title: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  /** Record-specific props select record layout when this is omitted. */
  variant?: "record" | "list";
  recordKey?: ReactNode;
  status?: ReactNode;
  /** Record facts, or the count and context beside a list title. */
  metadata?: ReactNode;
  metadataLeading?: ReactNode;
  /** Record actions that remain available in the compact layout. */
  compactActions?: ReactNode;
  presets?: {
    label: string;
    items: readonly { value: string; label: string }[];
    value: string | null;
    onValueChange: (value: string | null) => void;
  };
  toolbar?: ReactNode;
  loading?: boolean;
  loadingLabel?: string;
};

export function PageHeader({
  title,
  description,
  actions,
  variant: requestedVariant,
  recordKey,
  status,
  metadata,
  metadataLeading,
  compactActions,
  presets,
  toolbar,
  loading,
  loadingLabel,
  children,
  render,
  className,
  ...props
}: PageHeaderProps) {
  const t = useTranslations();
  const hasRecordContext =
    recordKey != null ||
    status != null ||
    metadata != null ||
    metadataLeading != null ||
    compactActions != null ||
    loading != null;
  const variant = requestedVariant ?? (hasRecordContext ? "record" : undefined);
  const heading = (
    <InlineOverflow as="h1" className={styles.title}>
      {title}
    </InlineOverflow>
  );
  const text = (
    <div className={styles.text}>
      {variant === "list" && metadata != null ? (
        <div className={styles.listTitle}>
          {heading}
          <span className={styles.listMetadata}>{metadata}</span>
        </div>
      ) : (
        heading
      )}
      {description != null && (
        <div className={styles.description}>{description}</div>
      )}
      {typeof children === "function" ? children({}) : children}
    </div>
  );
  const own = {
    className: partClassName(styles.header, className),
    "data-variant": variant,
    children: variant ? (
      loading ? (
        <div
          className={styles.loading}
          role="status"
          aria-label={loadingLabel ?? t("ui.patterns.pageHeader.loading")}
        >
          <Delayed>
            <div className={styles.loadingLines}>
              <Skeleton className={styles.loadingKey} />
              <Skeleton className={styles.loadingTitle} />
              <Skeleton className={styles.loadingMetadata} />
            </div>
          </Delayed>
        </div>
      ) : (
        <div className={styles.layout}>
          {variant === "record" && (recordKey != null || status != null) && (
            <div className={styles.recordContext}>
              {recordKey != null && (
                <span className={styles.recordKey}>{recordKey}</span>
              )}
              {status}
            </div>
          )}
          {text}
          {variant === "record" && metadata != null && (
            <div className={styles.metadata}>
              {metadataLeading}
              <div>{metadata}</div>
            </div>
          )}
          {presets && (
            <ToggleGroup
              className={styles.presets}
              aria-label={presets.label}
              value={presets.value == null ? [] : [presets.value]}
              onValueChange={([value]) => {
                presets.onValueChange(value ?? null);
              }}
            >
              {presets.items.map(({ value, label }) => (
                <span className={styles.presetItem} key={value}>
                  <span className={styles.presetSeparator} aria-hidden="true">
                    ·
                  </span>
                  <Toggle className={styles.preset} value={value}>
                    {label}
                  </Toggle>
                </span>
              ))}
            </ToggleGroup>
          )}
          {toolbar != null && <div className={styles.toolbar}>{toolbar}</div>}
          {(actions != null || compactActions != null) && (
            <div
              className={styles.variantActions}
              data-compact={compactActions != null ? "" : undefined}
            >
              {actions != null && (
                <div className={styles.primaryActions}>{actions}</div>
              )}
              {compactActions}
            </div>
          )}
        </div>
      )
    ) : (
      <>
        {text}
        {actions != null && <div className={styles.actions}>{actions}</div>}
      </>
    ),
  };

  return renderElement("header", mergeProps(own, props), render);
}
