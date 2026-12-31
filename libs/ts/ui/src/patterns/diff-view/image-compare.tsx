"use client";

import { ChevronsLeftRight } from "lucide-react";
import { useState, type CSSProperties, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { Icon } from "../../icon";
import css from "./image-compare.module.css";

type Layer = { src: string; alt: string } | { content: ReactNode };

export interface ImageCompareProps {
  before: Layer;
  after: Layer;
  beforeLabel?: string;
  afterLabel?: string;
  initialPosition?: number;
  onImageError?: (src: string) => void;
}

export function ImageCompare({
  before,
  after,
  beforeLabel,
  afterLabel,
  initialPosition = 50,
  onImageError,
}: ImageCompareProps) {
  const t = useTranslations();
  const [position, setPosition] = useState(initialPosition);
  const [sizes, setSizes] = useState<Readonly<Record<string, string>>>({});
  const startLabel = beforeLabel ?? t("ui.diffView.diffView.before");
  const endLabel = afterLabel ?? t("ui.diffView.diffView.after");
  const beforeSize = "src" in before ? sizes[before.src] : undefined;
  const afterSize = "src" in after ? sizes[after.src] : undefined;
  const differentSizes = beforeSize && afterSize && beforeSize !== afterSize;
  function layer(image: Layer) {
    return "content" in image ? (
      image.content
    ) : (
      <img
        className={css.image}
        src={image.src}
        alt={image.alt}
        onLoad={({ currentTarget }) => {
          const size = `${String(currentTarget.naturalWidth)}×${String(currentTarget.naturalHeight)}`;
          setSizes((previous) => ({ ...previous, [image.src]: size }));
        }}
        onError={() => {
          onImageError?.(image.src);
        }}
      />
    );
  }
  return (
    <div
      className={css.compare}
      data-separate={differentSizes || undefined}
      data-artwork={
        "content" in before && "content" in after ? true : undefined
      }
      style={{ "--image-split": `${String(position)}%` } as CSSProperties}
    >
      <figure className={css.before}>
        {layer(before)}
        {differentSizes && <figcaption>{startLabel}</figcaption>}
      </figure>
      <figure className={css.after}>
        {layer(after)}
        {differentSizes && <figcaption>{endLabel}</figcaption>}
      </figure>
      {!differentSizes && (
        <>
          <div className={css.divider} aria-hidden="true" />
          <span className={css.handle} aria-hidden="true">
            <Icon icon={ChevronsLeftRight} />
          </span>
          <input
            className={css.slider}
            type="range"
            min={0}
            max={100}
            value={position}
            onChange={(event) => {
              setPosition(event.currentTarget.valueAsNumber);
            }}
            aria-label={t("ui.diffView.diffView.imageCompare.sliderLabel")}
            aria-valuetext={t("ui.diffView.diffView.imageCompare.valueText", {
              before: startLabel,
              after: endLabel,
              position,
              remainder: 100 - position,
            })}
          />
        </>
      )}
    </div>
  );
}
