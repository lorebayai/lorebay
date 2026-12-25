import { useLayoutEffect, useRef, useState } from "react";

export function useQuestionPreview(
  question: string,
  enabled: boolean,
  more = "more",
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

      const words = question.split(/\s+/);
      const prefix = (length: number) =>
        words
          .slice(0, length)
          .join(" ")
          .replace(/[,.;:]$/, "");
      let low = 0;
      let high = words.length - 1;
      while (low < high) {
        const middle = Math.ceil((low + high) / 2);
        element.textContent = `${prefix(middle)}… ${more}`;
        if (element.offsetHeight <= maximum) low = middle;
        else high = middle - 1;
      }
      setPreview(prefix(low));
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
