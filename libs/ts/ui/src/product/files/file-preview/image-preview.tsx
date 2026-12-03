import { ZoomIn, ZoomOut } from "lucide-react";
import { useState, type ReactNode } from "react";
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
  labels: {
    zoom: zoomLabel = "Zoom",
    zoomIn = "Zoom in",
    zoomOut = "Zoom out",
    imagePreview = "Image preview",
  },
}: {
  image: ReactNode;
  labels: ImagePreviewLabels;
}) {
  const [zoom, setZoom] = useState(100);
  return (
    <div className={styles.frame}>
      <div className={styles.zoomControls} role="group" aria-label={zoomLabel}>
        <IconButton
          icon={ZoomOut}
          label={zoomOut}
          disabled={zoom === minZoom}
          focusableWhenDisabled
          onClick={() => {
            setZoom((value) => Math.max(minZoom, value - zoomStep));
          }}
        />
        <output aria-live="polite">{zoom}%</output>
        <IconButton
          icon={ZoomIn}
          label={zoomIn}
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
        aria-label={imagePreview}
      >
        <div
          className={styles.image}
          style={{
            width: `calc(var(--file-preview-image-width) * ${String(zoom / 100)})`,
          }}
        >
          {image}
        </div>
      </div>
    </div>
  );
}
