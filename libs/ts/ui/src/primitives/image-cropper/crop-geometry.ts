import { cropImage } from "@ui-sdk/react/image";

export const maxZoom = 3;

export interface ImageCropperFrame {
  zoom: number;
  /** Image offset as a fraction of the viewport width, positive to the right. */
  x: number;
  /** Image offset as a fraction of the viewport width, positive down. */
  y: number;
}

/** The selected square in natural image pixels, before applying the output mask. */
export interface ImageCropperCrop {
  x: number;
  y: number;
  size: number;
}

export interface Point {
  x: number;
  y: number;
}

export interface Geometry {
  viewport: number;
  selection: number;
  width: number;
  height: number;
}

export const fit: ImageCropperFrame = { zoom: 1, x: 0, y: 0 };
export const center: Point = { x: 0, y: 0 };

function clamp(value: number, low: number, high: number) {
  return Math.min(high, Math.max(low, value));
}

function finite(value: number, fallback: number) {
  return Number.isFinite(value) ? value : fallback;
}

function scaledShortSide({ width, height }: Geometry, zoom: number) {
  return zoom / Math.min(width, height);
}

export function limitFrame(
  geometry: Geometry,
  candidate: ImageCropperFrame,
  resistance = 0,
): ImageCropperFrame {
  const zoom = clamp(finite(candidate.zoom, 1), 1, maxZoom);
  const scale = scaledShortSide(geometry, zoom);
  const halfSelection = geometry.selection / (2 * geometry.viewport);
  function limit(offset: number, dimension: number) {
    const bound = Math.max(0, (dimension * scale) / 2 - halfSelection);
    const position = finite(offset, 0);
    const edge = clamp(position, -bound, bound);
    return edge + (position - edge) * resistance;
  }
  return {
    zoom,
    x: limit(candidate.x, geometry.width),
    y: limit(candidate.y, geometry.height),
  };
}

export function zoomFrame(
  frame: ImageCropperFrame,
  value: number,
  at = center,
) {
  const zoom = clamp(value, 1, maxZoom);
  const ratio = zoom / frame.zoom;
  return {
    zoom,
    x: at.x + (frame.x - at.x) * ratio,
    y: at.y + (frame.y - at.y) * ratio,
  };
}

export function cropOf(geometry: Geometry, frame: ImageCropperFrame) {
  const { viewport, selection, width, height } = geometry;
  const scale = scaledShortSide(geometry, frame.zoom);
  const size = Math.min(width, height, selection / viewport / scale);
  return {
    x: clamp(width / 2 - frame.x / scale - size / 2, 0, width - size),
    y: clamp(height / 2 - frame.y / scale - size / 2, 0, height - size),
    size,
  };
}

export function cropFile(
  image: HTMLImageElement,
  crop: ImageCropperCrop,
  variant: "round" | "square",
  name: string,
) {
  const size = Math.max(1, Math.min(512, Math.floor(crop.size)));
  return cropImage(
    image,
    { x: crop.x, y: crop.y, width: crop.size, height: crop.size },
    {
      width: size,
      height: size,
      shape: variant === "round" ? "circle" : "rectangle",
      name: `${name.replace(/\.[^.]+$/, "") || "image"}.png`,
    },
  );
}
