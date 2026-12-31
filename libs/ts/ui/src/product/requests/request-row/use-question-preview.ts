import { useLayoutEffect, useRef, useState } from "react";

const graphemeSegmenter = new Intl.Segmenter(undefined, {
  granularity: "grapheme",
});

export function useQuestionPreview(
  question: string,
  enabled: boolean,
  more: string,
) {
  const measure = useRef<HTMLSpanElement>(null);
  const firstAction = useRef<HTMLDivElement>(null);
  const [expandedQuestion, setExpandedQuestion] = useState<string>();
  const [preview, setPreview] = useState<string>();
  const expanded = expandedQuestion === question;

  useLayoutEffect(() => {
    const element = measure.current;
    if (!enabled || expanded || !element) return;

    function fit(element: HTMLSpanElement) {
      const lineHeight = Number.parseFloat(
        getComputedStyle(element).lineHeight,
      );
      const maximum = Math.ceil(lineHeight * 2);
      element.textContent = question;
      if (element.offsetHeight <= maximum) {
        setPreview(undefined);
        return;
      }

      const words = question.split(/\s+/u);
      const wordPrefix = (length: number) =>
        words
          .slice(0, length)
          .join(" ")
          .replace(/[,.;:]$/u, "");
      const graphemes = Array.from(
        graphemeSegmenter.segment(question),
        ({ segment }) => segment,
      );
      const graphemePrefix = (length: number) =>
        graphemes.slice(0, length).join("").trimEnd();

      const fitPrefix = (
        highBound: number,
        makePrefix: (length: number) => string,
      ) => {
        let low = 0;
        let high = highBound;
        while (low < high) {
          const middle = Math.ceil((low + high) / 2);
          element.textContent = `${makePrefix(middle)}… ${more}`;
          if (element.offsetHeight <= maximum) low = middle;
          else high = middle - 1;
        }
        return makePrefix(low);
      };

      const wordFit =
        words.length > 1 ? fitPrefix(words.length - 1, wordPrefix) : "";
      setPreview(
        wordFit || fitPrefix(Math.max(0, graphemes.length - 1), graphemePrefix),
      );
    }

    fit(element);
    let frame = 0;
    // Fitting resizes the observed parent, so it waits a frame to stay out of the observer's loop.
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        fit(element);
      });
    });
    observer.observe(element.parentElement ?? element);
    const onFontsLoaded = () => {
      fit(element);
    };
    document.fonts.addEventListener("loadingdone", onFontsLoaded);

    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      document.fonts.removeEventListener("loadingdone", onFontsLoaded);
    };
  }, [enabled, expanded, question, more]);

  return {
    measure,
    preview: enabled && !expanded ? preview : undefined,
    firstAction,
    expand: () => {
      setExpandedQuestion(question);
      requestAnimationFrame(() =>
        firstAction.current
          ?.querySelector<HTMLElement>("button:not(:disabled)")
          ?.focus({ preventScroll: true }),
      );
    },
  };
}
