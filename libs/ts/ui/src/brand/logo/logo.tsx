import lightAsset from "../../../design/brand/logo/src/lorebay-lockup-light.svg";
import darkAsset from "../../../design/brand/logo/src/lorebay-lockup-dark.svg";
import { cx } from "../../styles/cx";
import { assetUrl } from "../asset-url";
import styles from "./logo.module.css";

export interface LogoProps {
  size?: "md" | "lg";
  className?: string;
}

export function Logo({ size = "md", className }: LogoProps) {
  return (
    <>
      <img
        className={cx(styles.logo, styles.light, className)}
        data-size={size}
        src={assetUrl(lightAsset)}
        alt="Lorebay"
      />
      <img
        className={cx(styles.logo, styles.dark, className)}
        data-size={size}
        src={assetUrl(darkAsset)}
        alt="Lorebay"
      />
    </>
  );
}
