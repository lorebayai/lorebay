"use client";

import {
  startTransition,
  useCallback,
  useLayoutEffect,
  useRef,
  useState,
  type RefCallback,
  type RefObject,
} from "react";
import {
  Camera,
  type Home,
  type Insets,
  type Plane,
} from "./camera-controller";

type CameraSettings = {
  planes: readonly Plane[];
  level: number;
  shortcuts?: boolean;
  onLevel: (level: number) => void;
  insets: Insets;
  home: Home;
  /** Span used to determine whether the live edge is onscreen. */
  live: string;
  onFrame?: (camera: Camera) => void;
  onNow?: () => void;
  onAtNowChange?: (atNow: boolean) => void;
};

export interface CameraView {
  stage: RefCallback<HTMLDivElement>;
  world: RefCallback<HTMLDivElement>;
  camera: RefObject<Camera | null>;
  atNow: boolean;
}

export function useCanvasCamera(settings: CameraSettings): CameraView {
  const stageElement = useRef<HTMLDivElement>(null);
  const worldElement = useRef<HTMLDivElement>(null);
  const stage = useCallback<RefCallback<HTMLDivElement>>((node) => {
    stageElement.current = node;
  }, []);
  const world = useCallback<RefCallback<HTMLDivElement>>((node) => {
    worldElement.current = node;
  }, []);
  const camera = useRef<Camera | null>(null);
  const [atNow, setAtNow] = useState(true);
  const latest = useRef(settings);

  useLayoutEffect(() => {
    latest.current = settings;
  }, [settings]);

  useLayoutEffect(() => {
    const element = stageElement.current;
    const content = worldElement.current;
    if (!element || !content) return;
    let wasAtNow = true;
    const made = new Camera(element, content, {
      onNow: () => {
        latest.current.onNow?.();
      },
      onLevel: (next) => {
        startTransition(() => {
          latest.current.onLevel(next);
        });
      },
      onFrame: (cam) => {
        latest.current.onFrame?.(cam);
        const span =
          cam.plane.spans.find(({ id }) => id === latest.current.live) ??
          cam.plane.spans.at(-1);
        if (!span) return;
        const free = cam.frameBox;
        const left = span.x * cam.s + cam.x;
        const right = (span.x + span.w) * cam.s + cam.x;
        const seen = Math.min(right, free.x + free.w) - Math.max(left, free.x);
        const atNow = seen > Math.min(right - left, free.w) * 0.5;
        if (atNow !== wasAtNow) {
          wasAtNow = atNow;
          setAtNow(atNow);
          latest.current.onAtNowChange?.(atNow);
        }
      },
    });

    camera.current = made;
    Object.assign(made, {
      level: latest.current.level,
      shortcuts: latest.current.shortcuts ?? true,
      planes: latest.current.planes,
      insets: latest.current.insets,
      home: latest.current.home,
    });
    const unlisten = made.listen();
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      if (width !== made.view.w || height !== made.view.h)
        made.resize(width, height);
    });
    observer.observe(element);
    return () => {
      unlisten();
      observer.disconnect();
      camera.current = null;
    };
  }, []);

  const { planes, home, level, insets, shortcuts = true } = settings;
  useLayoutEffect(() => {
    const made = camera.current;
    if (!made) return;
    const geometryChanged = made.planes !== planes;
    const moved = made.level !== level;
    const previous = made.plane;
    Object.assign(made, { planes, home, insets, shortcuts });
    if (moved) made.commitLevel(level);
    else if (geometryChanged && !made.touched) made.goHome(true);
    else if (geometryChanged) made.rebase(previous);
  }, [planes, home, level, insets, shortcuts]);

  return { stage, world, camera, atNow };
}
