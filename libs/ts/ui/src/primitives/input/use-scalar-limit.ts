import { useRef, type CompositionEvent } from "react";
import { preserveEdgesWithinLimit } from "../../format/text-length";

/** Applies a scalar-value limit to a controlled field after IME composition. */
export function useScalarLimit(
  value: string,
  limit: number | undefined,
  commit: (value: string) => void,
) {
  const beforeComposition = useRef<string | null>(null);
  const completedComposition = useRef<{ raw: string; clipped: string } | null>(
    null,
  );
  return {
    compositionBaseline: () => beforeComposition.current,
    composition: {
      onCompositionStart() {
        beforeComposition.current = value;
        completedComposition.current = null;
      },
      onCompositionEnd(
        event: CompositionEvent<HTMLInputElement | HTMLTextAreaElement>,
      ) {
        const previous = beforeComposition.current;
        beforeComposition.current = null;
        if (previous === null || limit === undefined) return;
        const raw = event.currentTarget.value;
        const clipped = preserveEdgesWithinLimit(previous, raw, limit);
        completedComposition.current = { raw, clipped };
        if (clipped !== raw || clipped !== value) commit(clipped);
      },
    },
    limitChange: (next: string) => {
      if (limit === undefined || beforeComposition.current !== null)
        return next;
      // Some browsers send the final input after compositionend.
      const completed = completedComposition.current;
      completedComposition.current = null;
      if (completed?.raw === next) return completed.clipped;
      return preserveEdgesWithinLimit(completed?.clipped ?? value, next, limit);
    },
  };
}
