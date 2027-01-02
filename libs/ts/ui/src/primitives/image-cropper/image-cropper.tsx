"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  Slider,
  SliderControl,
  SliderIndicator,
  SliderThumb,
  SliderTrack,
} from "@ui-sdk/react/slider";
import { Minus, Plus } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
} from "react";
import { useFormats } from "../../format";
import { partClassName } from "../../styles/part-class-name";
import { Button } from "../button";
import { DialogFooter } from "../dialog";
import { IconButton } from "../icon-button";
import {
  center,
  cropFile,
  cropOf,
  fit,
  limitFrame,
  maxZoom,
  zoomFrame,
  type Geometry,
  type ImageCropperCrop,
  type ImageCropperFrame,
  type Point,
} from "./crop-geometry";
import styles from "./image-cropper.module.css";

export interface ImageCropperLabels {
  cancel: string;
  save: string;
  zoom: string;
  zoomIn: string;
  zoomOut: string;
  /** Describes the crop area's role after its name. */
  cropArea: string;
  openFailed: string;
  saveFailed: string;
}

export interface ImageCropperProps extends Omit<
  PartProps<"div">,
  "children" | "onCancel"
> {
  src: string;
  /** Use a same-origin URL or opt in to CORS when the source permits it. */
  crossOrigin?: "anonymous" | "use-credentials";
  name?: string;
  /** Accessible name of the crop area. */
  label: string;
  /** Replaces the built-in English control and error text. */
  labels?: Partial<ImageCropperLabels>;
  variant?: "round" | "square";
  size?: "desktop" | "phone";
  disabled?: boolean;
  initialFrame?: ImageCropperFrame;
  stickyActions?: boolean;
  onCropChange?: (crop: ImageCropperCrop) => void;
  /** Reports the clamped frame so an editor can restore it in a different presentation. */
  onFrameChange?: (frame: ImageCropperFrame) => void;
  /** Receives a PNG up to 512px square, with transparent corners for round crops. */
  onSave: (file: File, crop: ImageCropperCrop) => void;
  /** Runs after the last saved or initial frame is restored. */
  onCancel?: () => void;
}

interface Gesture {
  frame: ImageCropperFrame;
  midpoint: Point;
  distance: number;
}

function focalPoint(
  pointers: ReadonlyMap<number, Point>,
): Omit<Gesture, "frame"> {
  const [first, second] = pointers.values();
  if (!first) return { midpoint: center, distance: 0 };
  if (!second) return { midpoint: first, distance: 0 };
  return {
    midpoint: { x: (first.x + second.x) / 2, y: (first.y + second.y) / 2 },
    distance: Math.hypot(first.x - second.x, first.y - second.y),
  };
}

function relativePoint(point: Point, viewport: HTMLElement) {
  const { left, top, width, height } = viewport.getBoundingClientRect();
  return {
    x: (point.x - left - width / 2) / width,
    y: (point.y - top - height / 2) / width,
  };
}

const arrows: Readonly<Record<string, Point | undefined>> = {
  ArrowLeft: { x: -1, y: 0 },
  ArrowRight: { x: 1, y: 0 },
  ArrowUp: { x: 0, y: -1 },
  ArrowDown: { x: 0, y: 1 },
};
const dragResistance = 0.2;

export function ImageCropper(props: ImageCropperProps) {
  return <ImageCropperEditor key={props.src} {...props} />;
}

function ImageCropperEditor({
  src,
  crossOrigin,
  name = "image",
  label,
  labels,
  variant = "round",
  size = "desktop",
  disabled = false,
  initialFrame = fit,
  stickyActions,
  onCropChange,
  onFrameChange,
  onSave,
  onCancel,
  render,
  className,
  ...props
}: ImageCropperProps) {
  const t = useTranslations();
  const formats = useFormats();
  const defaultLabels: ImageCropperLabels = {
    cancel: t("ui.primitives.imageCropper.cancel"),
    save: t("ui.primitives.imageCropper.save"),
    zoom: t("ui.primitives.imageCropper.zoom"),
    zoomIn: t("ui.primitives.imageCropper.zoomIn"),
    zoomOut: t("ui.primitives.imageCropper.zoomOut"),
    cropArea: t("ui.primitives.imageCropper.cropArea"),
    openFailed: t("ui.primitives.imageCropper.openFailed"),
    saveFailed: t("ui.primitives.imageCropper.saveFailed"),
  };
  const text = { ...defaultLabels, ...labels };
  const view = useRef<HTMLDivElement>(null);
  const mask = useRef<HTMLDivElement>(null);
  const image = useRef<HTMLImageElement>(null);
  const geometry = useRef<Geometry>(null);
  const frame = useRef(initialFrame);
  const committed = useRef(initialFrame);
  const pointers = useRef(new Map<number, Point>());
  const gesture = useRef<Gesture>(null);
  const pending = useRef<symbol | null>(null);
  const mounted = useRef(false);
  const [imageState, setImageState] = useState<"loading" | "ready" | "error">(
    "loading",
  );
  const [zoom, setZoom] = useState(1);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState(false);
  const locked = disabled || saving || imageState !== "ready";

  function apply(candidate: ImageCropperFrame, smooth = false, resistance = 0) {
    const measured = geometry.current;
    const element = image.current;
    if (!measured || !element) return;
    const next = limitFrame(measured, candidate, resistance);
    const { viewport } = measured;
    frame.current = next;
    element.toggleAttribute("data-settling", smooth);
    element.style.transform = `translate(${String(next.x * viewport)}px, ${String(next.y * viewport)}px) scale(${String(next.zoom)})`;
    setZoom(next.zoom);
    if (onCropChange || onFrameChange) {
      const settled = limitFrame(measured, next);
      onCropChange?.(cropOf(measured, settled));
      onFrameChange?.(settled);
    }
  }

  const layout = useEffectEvent(() => {
    const viewport = view.current;
    const border = mask.current;
    const element = image.current;
    if (!viewport || !border || !element || !viewport.clientWidth) return;
    const { naturalWidth: width, naturalHeight: height } = element;
    if (!width || !height || !border.clientWidth) return;
    const measured = {
      viewport: viewport.clientWidth,
      selection: border.offsetWidth,
      width,
      height,
    };
    const scale = measured.viewport / Math.min(width, height);
    const imageWidth = width * scale;
    const imageHeight = height * scale;
    geometry.current = measured;
    Object.assign(element.style, {
      width: `${String(imageWidth)}px`,
      height: `${String(imageHeight)}px`,
      left: `${String((measured.viewport - imageWidth) / 2)}px`,
      top: `${String((measured.viewport - imageHeight) / 2)}px`,
    });
    apply(frame.current);
    if (pointers.current.size) beginGesture();
  });

  useLayoutEffect(() => {
    const element = view.current;
    if (!element || imageState !== "ready") return;
    layout();
    const observer = new ResizeObserver(() => {
      layout();
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [imageState, size]);

  useLayoutEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);

  const trackpadZoom = useEffectEvent((event: WheelEvent) => {
    const viewport = view.current;
    if (!event.ctrlKey || !viewport || locked || gesture.current) return;
    event.preventDefault();
    const at = relativePoint({ x: event.clientX, y: event.clientY }, viewport);
    apply(
      zoomFrame(
        frame.current,
        frame.current.zoom * Math.exp(-event.deltaY * 0.01),
        at,
      ),
    );
  });

  useEffect(() => {
    const viewport = view.current;
    if (!viewport) return;
    const wheel = (event: WheelEvent) => {
      trackpadZoom(event);
    };
    viewport.addEventListener("wheel", wheel, { passive: false });
    return () => {
      viewport.removeEventListener("wheel", wheel);
    };
  }, []);

  function beginGesture() {
    const measured = geometry.current;
    if (!measured) return;
    // Rebase from the unresisted offset so the next move doesn't damp the edge twice.
    gesture.current = {
      frame: limitFrame(measured, frame.current, 1 / dragResistance),
      ...focalPoint(pointers.current),
    };
  }

  function start(event: PointerEvent<HTMLDivElement>) {
    const element = image.current;
    const measured = geometry.current;
    if (
      !element ||
      !measured ||
      locked ||
      event.button !== 0 ||
      pointers.current.size >= 2
    )
      return;
    event.preventDefault();
    event.currentTarget.focus({ preventScroll: true });
    event.currentTarget.setPointerCapture(event.pointerId);
    if (element.hasAttribute("data-settling")) {
      const matrix = new DOMMatrixReadOnly(getComputedStyle(element).transform);
      apply(
        {
          zoom: matrix.a,
          x: matrix.e / measured.viewport,
          y: matrix.f / measured.viewport,
        },
        false,
        1,
      );
    }
    pointers.current.set(event.pointerId, {
      x: event.clientX,
      y: event.clientY,
    });
    event.currentTarget.dataset.dragging = "";
    beginGesture();
  }

  function move(event: PointerEvent<HTMLDivElement>) {
    const start = gesture.current;
    const measured = geometry.current;
    if (!start || !measured || locked || !pointers.current.has(event.pointerId))
      return;
    pointers.current.set(event.pointerId, {
      x: event.clientX,
      y: event.clientY,
    });
    const { midpoint, distance } = focalPoint(pointers.current);
    const next = start.distance
      ? zoomFrame(
          start.frame,
          (start.frame.zoom * distance) / start.distance,
          relativePoint(start.midpoint, event.currentTarget),
        )
      : start.frame;
    apply(
      {
        zoom: next.zoom,
        x: next.x + (midpoint.x - start.midpoint.x) / measured.viewport,
        y: next.y + (midpoint.y - start.midpoint.y) / measured.viewport,
      },
      false,
      dragResistance,
    );
  }

  function end(event: PointerEvent<HTMLDivElement>) {
    if (!pointers.current.delete(event.pointerId)) return;
    if (pointers.current.size) {
      beginGesture();
      return;
    }
    gesture.current = null;
    delete event.currentTarget.dataset.dragging;
    apply(frame.current, true);
  }

  function stepZoom(delta: number, smooth = false) {
    apply(zoomFrame(frame.current, frame.current.zoom + delta), smooth);
  }

  function keyDown(event: KeyboardEvent<HTMLDivElement>) {
    const measured = geometry.current;
    if (
      !measured ||
      locked ||
      gesture.current ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey
    )
      return;
    const arrow = Object.hasOwn(arrows, event.key)
      ? arrows[event.key]
      : undefined;
    if (arrow) {
      event.preventDefault();
      const step = (event.shiftKey ? 32 : 8) / measured.viewport;
      apply({
        zoom: frame.current.zoom,
        x: frame.current.x + arrow.x * step,
        y: frame.current.y + arrow.y * step,
      });
    } else if (["+", "=", "-", "_", "−"].includes(event.key)) {
      event.preventDefault();
      stepZoom(event.key === "+" || event.key === "=" ? 0.1 : -0.1);
    }
  }

  function cancel() {
    pending.current = null;
    setSaving(false);
    setSaveError(false);
    apply(committed.current, true);
    onCancel?.();
  }

  async function save() {
    const measured = geometry.current;
    const element = image.current;
    if (!measured || !element || locked || pending.current) return;
    const snapshot = limitFrame(measured, frame.current);
    const crop = cropOf(measured, snapshot);
    const request = Symbol();
    pending.current = request;
    setSaving(true);
    setSaveError(false);
    const file = await cropFile(element, crop, variant, name).catch(
      () => undefined,
    );
    // Only an explicit cancellation invalidates the accepted encode.
    if (pending.current !== request) return;
    pending.current = null;
    if (mounted.current) setSaving(false);
    if (!file) {
      if (mounted.current) setSaveError(true);
      return;
    }
    try {
      onSave(file, crop);
      if (mounted.current) committed.current = snapshot;
    } catch {
      if (mounted.current) setSaveError(true);
    }
  }

  const cancelButton = (
    <Button key="cancel" type="button" onClick={cancel}>
      {text.cancel}
    </Button>
  );
  const saveButton = (
    <Button
      key="save"
      type="button"
      variant="primary"
      loading={saving}
      disabled={locked}
      onClick={() => {
        void save();
      }}
    >
      {text.save}
    </Button>
  );

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.root, className),
        "data-variant": variant,
        "data-size": size,
        "data-ends-as-dialog": "",
        "data-sticky-actions": stickyActions || undefined,
        children: (
          <>
            <div
              ref={view}
              className={styles.viewport}
              role="group"
              aria-label={label}
              aria-roledescription={text.cropArea}
              aria-busy={imageState === "loading" || undefined}
              aria-disabled={disabled || undefined}
              data-inactive={locked || undefined}
              tabIndex={disabled || imageState === "error" ? -1 : 0}
              onPointerDown={start}
              onPointerMove={move}
              onPointerUp={end}
              onPointerCancel={end}
              onLostPointerCapture={end}
              onKeyDown={keyDown}
            >
              <img
                ref={image}
                className={styles.image}
                src={src}
                alt=""
                crossOrigin={crossOrigin}
                draggable={false}
                hidden={imageState !== "ready"}
                onLoad={() => {
                  setImageState("ready");
                }}
                onError={() => {
                  setImageState("error");
                }}
              />
              <div
                ref={mask}
                className={styles.mask}
                hidden={imageState !== "ready"}
              />
            </div>
            <div className={styles.zoom}>
              <IconButton
                type="button"
                icon={Minus}
                label={text.zoomOut}
                className={styles.zoomButton}
                disabled={locked || zoom <= 1.001}
                focusableWhenDisabled={!locked}
                onClick={(event) => {
                  stepZoom(-0.25, event.detail !== 0);
                }}
              />
              <Slider
                value={zoom}
                min={1}
                max={maxZoom}
                step={0.02}
                format={() => formats.percent(zoom)}
                disabled={locked}
                className={styles.slider}
                data-zoomed={zoom > 1 || undefined}
                onKeyDownCapture={(event) => {
                  if (!locked && Object.hasOwn(arrows, event.key)) {
                    event.preventDefault();
                    event.stopPropagation();
                    stepZoom(
                      event.key === "ArrowLeft" || event.key === "ArrowDown"
                        ? -0.1
                        : 0.1,
                    );
                  }
                }}
                onValueChange={(value) => {
                  apply(zoomFrame(frame.current, value));
                }}
              >
                <SliderControl className={styles.sliderControl}>
                  <SliderTrack className={styles.track}>
                    <SliderIndicator className={styles.indicator} />
                    <SliderThumb
                      className={styles.thumb}
                      aria-label={text.zoom}
                    />
                  </SliderTrack>
                </SliderControl>
              </Slider>
              <IconButton
                type="button"
                icon={Plus}
                label={text.zoomIn}
                className={styles.zoomButton}
                disabled={locked || zoom >= maxZoom - 0.001}
                focusableWhenDisabled={!locked}
                onClick={(event) => {
                  stepZoom(0.25, event.detail !== 0);
                }}
              />
            </div>
            {(imageState === "error" || saveError) && (
              <p className={styles.error} role="alert">
                {imageState === "error" ? text.openFailed : text.saveFailed}
              </p>
            )}
            <DialogFooter
              className={styles.actions}
              data-sheet={size === "phone" || undefined}
            >
              {cancelButton}
              {saveButton}
            </DialogFooter>
          </>
        ),
      },
      props,
    ),
    render,
  );
}
