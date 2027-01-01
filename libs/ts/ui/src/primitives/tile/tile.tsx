"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { LucideIcon } from "lucide-react";
import { useState } from "react";
import { Icon } from "../../icon";
import { partClassName } from "../../styles/part-class-name";
import styles from "./tile.module.css";

export type TileProps = Omit<PartProps<"span">, "children"> &
  (
    | { letter: string; icon?: never; image?: never }
    | { icon: LucideIcon; letter?: never; image?: never }
    | {
        /** Fills the tile; the letter shows while no image can load. */
        image: { src: string; fallbackLetter: string };
        letter?: never;
        icon?: never;
      }
  ) & {
    /** Provide the full name when adjacent text does not identify the tile. */
    label?: string;
    tone?: "tint-1" | "tint-2" | "tint-3" | "inverse";
    variant?: "mark" | "label";
    size?: "xs" | "sm" | "md" | "phone" | "lg";
  };

export function Tile({
  letter,
  icon,
  image,
  label,
  tone = "tint-1",
  variant = "mark",
  size = "md",
  render,
  className,
  ...props
}: TileProps) {
  const [failedSource, setFailedSource] = useState<string>();
  const filled = image && failedSource !== image.src ? image : undefined;
  const own = {
    className: partClassName(styles.tile, className),
    "data-tone": tone,
    "data-variant": variant,
    "data-size": size,
    "data-image": filled ? "" : undefined,
    "aria-hidden": label ? undefined : true,
    "aria-label": label,
    role: label ? "img" : undefined,
    children: filled ? (
      <img
        className={styles.image}
        src={filled.src}
        alt=""
        // The browser can report a failure before hydration attaches onError.
        ref={(node) => {
          if (node?.complete && node.naturalWidth === 0) {
            setFailedSource(filled.src);
          }
        }}
        onError={() => {
          setFailedSource(filled.src);
        }}
      />
    ) : icon ? (
      <Icon icon={icon} className={styles.icon} />
    ) : image ? (
      image.fallbackLetter
    ) : (
      letter
    ),
  };

  return renderElement("span", mergeProps(own, props), render);
}
