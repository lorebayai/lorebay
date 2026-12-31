"use client";

import { useRef, type CompositionEvent } from "react";
import { preserveEdgesWithinLimit } from "./text-length";

/** Applies a scalar-value limit to a controlled field after IME composition. */
export function useScalarLimit(
  value: string,
  limit: number | undefined,
  commit: (value: string) => void,
) {
  const beforeComposition = useRef<string | null>(null);
  return {
    composition: {
      onCompositionStart() {
        beforeComposition.current = value;
      },
      onCompositionEnd(
        event: CompositionEvent<HTMLInputElement | HTMLTextAreaElement>,
      ) {
        const previous = beforeComposition.current;
        beforeComposition.current = null;
        if (previous === null || limit === undefined) return;
        const next = preserveEdgesWithinLimit(
          previous,
          event.currentTarget.value,
          limit,
        );
        if (next !== value) commit(next);
      },
    },
    limitChange: (next: string) => {
      return limit === undefined || beforeComposition.current !== null
        ? next
        : preserveEdgesWithinLimit(value, next, limit);
    },
  };
}
