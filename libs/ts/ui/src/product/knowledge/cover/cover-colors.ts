import type { CoverHue } from "./cover";
import styles from "./cover-colors.module.css";

export function coverColors(hue: CoverHue) {
  return styles[hue];
}
