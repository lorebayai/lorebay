import { useRef, type CompositionEvent } from "react";
import { preserveEdgesWithinLimit } from "../../format/text-length";

/** Applies a scalar-value limit to a controlled field after IME composition. */
export function useScalarLimit(
  value: string,
  limit: number | undefined,
  commit: (value: string) => void,
) {
  const activeComposition = useRef<{ baseline: string; draft: string } | null>(
    null,
  );
  const completedComposition = useRef<{ raw: string; clipped: string } | null>(
    null,
  );
  return {
    compositionBaseline: () => activeComposition.current?.baseline ?? null,
    composition: {
      onCompositionStart() {
        activeComposition.current = { baseline: value, draft: value };
        completedComposition.current = null;
      },
      onCompositionEnd(
        event: CompositionEvent<HTMLInputElement | HTMLTextAreaElement>,
      ) {
        const active = activeComposition.current;
        activeComposition.current = null;
        if (!active || limit === undefined) return;
        const raw = event.currentTarget.value;
        const clipped = preserveEdgesWithinLimit(active.baseline, raw, limit);
        completedComposition.current = { raw, clipped };
        if (clipped !== raw || clipped !== value || clipped !== active.draft) {
          commit(clipped);
        }
      },
    },
    limitChange: (next: string) => {
      if (limit === undefined) return next;
      if (activeComposition.current) {
        activeComposition.current.draft = next;
        return next;
      }
      // Some browsers send the final input after compositionend.
      const completed = completedComposition.current;
      completedComposition.current = null;
      if (completed?.raw === next) return completed.clipped;
      return preserveEdgesWithinLimit(completed?.clipped ?? value, next, limit);
    },
  };
}
