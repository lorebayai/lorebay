"use client";

import { useTranslations } from "#translator";
import { ZoomIn, ZoomOut } from "lucide-react";
import {
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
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
  const [naturalSize, setNaturalSize] = useState({ width: 0, ratio: 1 });
  const imageWrapper = useRef<HTMLDivElement>(null);
  const readSize = useCallback(
    (element: HTMLImageElement | null | undefined) => {
      if (!element?.complete || element.naturalHeight === 0) return;
      const { naturalWidth: width, naturalHeight } = element;
      const ratio = width / naturalHeight;
      setNaturalSize((size) =>
        size.width === width && size.ratio === ratio ? size : { width, ratio },
      );
    },
    [],
  );
  useLayoutEffect(() => {
    if (naturalAspect) readSize(imageWrapper.current?.querySelector("img"));
  }, [image, naturalAspect, readSize]);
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
        style={
          naturalAspect
            ? ({
                "--image-natural-width": `${String(naturalSize.width)}px`,
                "--image-ratio": naturalSize.ratio,
              } as CSSProperties)
            : undefined
        }
      >
        <div
          className={naturalAspect ? styles.naturalImage : styles.image}
          ref={imageWrapper}
          onLoadCapture={
            naturalAspect
              ? (event) => {
                  if (event.target instanceof HTMLImageElement)
                    readSize(event.target);
                }
              : undefined
          }
          style={{
            width: naturalAspect
              ? `calc(var(--image-fit-width) * ${String(zoom / 100)})`
              : `calc(var(--file-preview-image-width) * ${String(zoom / 100)})`,
          }}
        >
          {image}
        </div>
      </div>
    </div>
  );
}
