"use client";

import { useTranslations } from "#translator";
import { ZoomIn, ZoomOut } from "lucide-react";
import { useState, type ReactNode } from "react";
import { useFormats } from "../../../format";
import { IconButton } from "../../../primitives/icon-button";
import { cx } from "../../../styles/cx";
import styles from "./file-preview.module.css";

const minZoom = 50;
const maxZoom = 200;
const zoomStep = 25;

export type ImagePreviewLabels = {
  zoom?: string;
  zoomIn?: string;
  zoomOut?: string;
  imagePreview?: string;
};

export function ImagePreview({
  image,
  labels: { zoom: zoomLabel, zoomIn, zoomOut, imagePreview } = {},
  naturalAspect,
}: {
  image: ReactNode;
  labels?: ImagePreviewLabels;
  naturalAspect?: boolean;
}) {
  const t = useTranslations();
  const format = useFormats();
  const [zoom, setZoom] = useState(100);
  const [naturalWidth, setNaturalWidth] = useState(0);
  return (
    <div className={cx(styles.frame, naturalAspect && styles.naturalFrame)}>
      <div
        className={styles.zoomControls}
        role="group"
        aria-label={zoomLabel ?? t("ui.files.imagePreview.zoom")}
      >
        <IconButton
          icon={ZoomOut}
          label={zoomOut ?? t("ui.files.imagePreview.zoomOut")}
          disabled={zoom === minZoom}
          focusableWhenDisabled
          onClick={() => {
            setZoom((value) => Math.max(minZoom, value - zoomStep));
          }}
        />
        <output aria-live="polite">{format.percent(zoom / 100)}</output>
        <IconButton
          icon={ZoomIn}
          label={zoomIn ?? t("ui.files.imagePreview.zoomIn")}
          disabled={zoom === maxZoom}
          focusableWhenDisabled
          onClick={() => {
            setZoom((value) => Math.min(maxZoom, value + zoomStep));
          }}
        />
      </div>
      <div
        className={cx(styles.view, styles.imageView)}
        tabIndex={0}
        role="region"
        aria-label={imagePreview ?? t("ui.files.imagePreview.imagePreview")}
      >
        <div
          className={naturalAspect ? styles.naturalImage : styles.image}
          onLoadCapture={
            naturalAspect
              ? (event) => {
                  if (event.target instanceof HTMLImageElement) {
                    setNaturalWidth(event.target.naturalWidth);
                  }
                }
              : undefined
          }
          style={{
            width: naturalAspect
              ? `calc(min(100cqi, ${String(naturalWidth)}px) * ${String(zoom / 100)})`
              : `calc(var(--file-preview-image-width) * ${String(zoom / 100)})`,
          }}
        >
          {image}
        </div>
      </div>
    </div>
  );
}
