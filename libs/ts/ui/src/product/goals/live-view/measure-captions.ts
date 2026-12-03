"use client";

import { useEffect, useState } from "react";
import { measureCaptions, type Caption } from "./caption-probes";

export type { Caption } from "./caption-probes";

export function fontFamilyOf(element: HTMLElement | null) {
  return element ? getComputedStyle(element).fontFamily : "sans-serif";
}

const widths = new Map<string, number>();
const maxCachedCaptions = 4096;
const key = ({ font, words, lines }: Caption) =>
  `${font}\n${String(lines)}\n${words}`;

export function captionWidth(caption: Caption) {
  return widths.get(key(caption)) ?? 0;
}

/** Measure exact browser word breaks while the stage and keyboard stay responsive. */
export function useCaptionWidths(
  captions: readonly Caption[],
  enabled: boolean,
) {
  const [, refresh] = useState(0);
  const ready =
    enabled && captions.every((caption) => widths.has(key(caption)));

  useEffect(() => {
    if (!enabled || ready) return;
    const current = new Map(captions.map((caption) => [key(caption), caption]));
    const pending = [...current.values()].filter(
      (caption) => !widths.has(key(caption)),
    );
    return measureCaptions(pending, (result) => {
      for (const [caption, width] of result) widths.set(key(caption), width);
      for (const cached of widths.keys()) {
        if (widths.size <= maxCachedCaptions) break;
        if (!current.has(cached)) widths.delete(cached);
      }
      refresh((value) => value + 1);
    });
  }, [captions, enabled, ready]);

  return ready;
}
