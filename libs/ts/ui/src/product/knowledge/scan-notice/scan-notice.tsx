"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Info, ScanEye } from "lucide-react";
import { Icon } from "../../../icon";
import { IconButton } from "../../../primitives/icon-button";
import {
  Popover,
  PopoverContent,
  PopoverDescription,
  PopoverTrigger,
  type PopoverProps,
} from "../../../primitives/popover";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./scan-notice.module.css";

export type ScanNoticeProps = Omit<PartProps<"span">, "children"> & {
  /** A scanned file renders no notice. */
  scanned?: boolean;
} & (
    | { variant?: "caption"; reason?: never; presentation?: never }
    | {
        variant: "header";
        reason: string;
        presentation?: PopoverProps["presentation"];
      }
  );

export function ScanNotice({
  className,
  render,
  scanned,
  variant = "caption",
  reason,
  presentation,
  ...props
}: ScanNoticeProps) {
  const t = useTranslations();
  if (scanned) return null;

  const noticeLabel = t("ui.knowledgeParts.scanNotice.notScanned");
  const infoLabel = t("ui.knowledgeParts.scanNotice.whyNotScanned");
  const details =
    variant === "header" ? (
      <Popover presentation={presentation}>
        <PopoverTrigger
          render={
            <IconButton
              icon={Info}
              label={infoLabel}
              size="sm"
              className={styles.trigger}
            />
          }
        />
        <PopoverContent aria-label={infoLabel} sideOffset={6}>
          <PopoverDescription>{reason}</PopoverDescription>
        </PopoverContent>
      </Popover>
    ) : undefined;

  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(styles.notice, className),
        "data-variant": variant,
        children: (
          <>
            <Icon className={styles.mark} icon={ScanEye} />
            <span className={styles.label}>{noticeLabel}</span>
            {details}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
