import lightAsset from "../../../design/brand/logo/src/lorebay-mark.svg";
import darkAsset from "../../../design/brand/logo/src/lorebay-mark-dark.svg";
import { cx } from "../../styles/cx";
import { assetUrl } from "../asset-url";
import styles from "./mark.module.css";

export interface MarkProps {
  size?: "md" | "lg";
  className?: string;
}

export function Mark({ size = "md", className }: MarkProps) {
  return (
    <>
      <img
        className={cx(styles.mark, styles.light, className)}
        data-size={size}
        src={assetUrl(lightAsset)}
        alt="Lorebay"
      />
      <img
        className={cx(styles.mark, styles.dark, className)}
        data-size={size}
        src={assetUrl(darkAsset)}
        alt="Lorebay"
      />
    </>
  );
}
