import type { ReactNode } from "react";
import type { ImportedAsset } from "../../imported-asset";
import { cx } from "../../styles/cx";
import { assetUrl } from "../asset-url";
import { toolMarks, toolViewBoxes } from "./tool-marks";
import { findProvider, findTool } from "./vendors";
import styles from "./vendor-mark.module.css";

export interface VendorMarkProps {
  /** A sign-in provider's ID, or an agent's vendor code or name. */
  vendor: string;
  /** Limits the lookup to one table. */
  kind?: "provider" | "tool";
  /** A tool mark's brand color; without it, the text color. Provider marks keep their own. */
  tone?: "brand";
  /** Drawn for an unknown vendor; nothing by default. */
  fallback?: ReactNode;
  className?: string;
}

/** Another company's mark, hidden from screen readers: write its name beside it. */
export function VendorMark({
  vendor,
  kind,
  tone,
  fallback,
  className,
}: VendorMarkProps) {
  const provider = kind === "tool" ? undefined : findProvider(vendor);
  if (provider) {
    const image = (asset: ImportedAsset, theme?: string) => (
      <img
        className={cx(styles.mark, theme, className)}
        src={assetUrl(asset)}
        alt=""
        width={20}
        height={20}
      />
    );
    const { mark } = provider;
    if (typeof mark === "string" || !("light" in mark)) return image(mark);
    return (
      <>
        {image(mark.light, styles.light)}
        {image(mark.dark, styles.dark)}
      </>
    );
  }

  const tool = kind === "provider" ? undefined : findTool(vendor);
  if (!tool?.mark) return fallback;
  return (
    <svg
      className={cx(styles.mark, className)}
      viewBox={toolViewBoxes[tool.mark] ?? "0 0 24 24"}
      fill="currentColor"
      aria-hidden="true"
      focusable="false"
      data-vendor={tool.mark}
      data-tone={tone}
    >
      <path d={toolMarks[tool.mark]} />
    </svg>
  );
}

/** Corner badge for a tool mark; renders nothing when the vendor has no mark. */
export function ToolBadge({
  vendor,
  className,
  glyphClassName,
}: {
  vendor: string;
  className?: string;
  glyphClassName?: string;
}) {
  if (!findTool(vendor)?.mark) return null;
  return (
    <span className={className}>
      <VendorMark vendor={vendor} kind="tool" className={glyphClassName} />
    </span>
  );
}
