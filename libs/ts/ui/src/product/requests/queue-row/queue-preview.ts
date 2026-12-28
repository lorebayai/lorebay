import { useLayoutEffect, useState, type RefObject } from "react";

function firstDifference(words: string, other: string) {
  let offset = 0;
  while (offset < words.length && words[offset] === other[offset]) offset++;
  return offset;
}

export function useQueuePreview(
  original: RefObject<HTMLElement | null>,
  words: string,
  waitingWords: readonly string[] | undefined,
) {
  const [preview, setPreview] = useState<{ words: string; excerpt: string }>();
  const hasComparison = waitingWords?.some((other) => other !== words);

  useLayoutEffect(() => {
    const label = original.current;
    if (!label || !waitingWords?.length) return;
    const differences = waitingWords
      .filter((other) => other !== words)
      .map((other) => firstDifference(words, other));
    if (!differences.length) return;

    function measure(label: HTMLElement) {
      if (label.scrollHeight <= label.clientHeight) {
        setPreview(undefined);
        return;
      }
      const bottom = label.getBoundingClientRect().bottom;
      const range = document.createRange();
      const walker = document.createTreeWalker(label, NodeFilter.SHOW_TEXT);
      const hidden = differences.filter((offset) => {
        walker.currentNode = label;
        for (let node = walker.nextNode(); node; node = walker.nextNode()) {
          const length = node.textContent?.length ?? 0;
          if (offset < length) {
            range.setStart(node, offset);
            range.setEnd(node, offset + 1);
            return range.getBoundingClientRect().bottom > bottom;
          }
          offset -= length;
        }
        return true;
      });
      if (!hidden.length) {
        setPreview(undefined);
        return;
      }

      const graphemes = [...new Intl.Segmenter().segment(words)];
      const first = Math.min(...hidden);
      const last = Math.max(...hidden);
      const start = graphemes.filter(({ index }) => index < first).length;
      const end = graphemes.filter(({ index }) => index <= last).length;
      const beginning = words.slice(0, graphemes[16]?.index);
      const opening = beginning.replace(/\s+\S*$/u, "") || beginning;
      const context = graphemes[Math.max(0, start - 10)]?.index ?? first;
      const tail = graphemes[end + 14]?.index;
      const difference = words.slice(context, tail).trim();
      const plain = (text: string) => text.replace(/[\u2066-\u2069]/gu, "");
      const excerpt = `${plain(opening)} … ${plain(difference)}${tail === undefined ? "" : "…"}`;
      setPreview((current) =>
        current?.words === words && current.excerpt === excerpt
          ? current
          : { words, excerpt },
      );
    }

    const update = () => {
      measure(label);
    };
    const resize = new ResizeObserver(update);
    resize.observe(label);
    document.fonts.addEventListener("loadingdone", update);
    return () => {
      resize.disconnect();
      document.fonts.removeEventListener("loadingdone", update);
    };
  }, [original, waitingWords, words]);

  return hasComparison && preview?.words === words
    ? preview.excerpt
    : undefined;
}
