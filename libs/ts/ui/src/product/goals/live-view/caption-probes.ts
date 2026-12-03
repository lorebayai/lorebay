export type Caption = { font: string; words: string; lines: 1 | 3 };

type Probe = {
  caption: Caption;
  low: number;
  high: number;
  candidate?: number;
};

const batchSize = 16;
const lineHeight = 20;
const collapsed = /^[\t\n\f\r ]*$/u;

/** Search exact word breaks without alternating layout reads and writes in a task. */
export function measureCaptions(
  captions: readonly Caption[],
  complete: (widths: ReadonlyMap<Caption, number>) => void,
): () => void {
  const island = document.createElement("div");
  island.style.cssText =
    "position:fixed;inset:0 auto auto 0;inline-size:0;block-size:0;contain:strict;visibility:hidden;pointer-events:none";
  const results = new Map<Caption, number>();
  const active = new Map<HTMLElement, Probe>();
  const nextWidths = new Map<HTMLElement, number>();
  const finished: HTMLElement[] = [];
  let next = 0;
  let frame = 0;

  function write() {
    frame = 0;
    for (const element of finished.splice(0)) {
      observer.unobserve(element);
      element.remove();
      active.delete(element);
    }
    for (const [element, width] of nextWidths) {
      element.style.width = String(width) + "px";
    }
    nextWidths.clear();

    while (active.size < batchSize && next < captions.length) {
      const caption = captions[next++];
      if (!caption) break;
      if (collapsed.test(caption.words)) {
        results.set(caption, 3);
        continue;
      }
      const element = document.createElement("span");
      element.style.cssText =
        "position:absolute;inset:0 auto auto 0;display:block;white-space:normal;text-wrap:balance;width:max-content";
      element.style.font = caption.font;
      element.style.lineHeight = String(lineHeight) + "px";
      element.textContent = caption.words;
      active.set(element, { caption, low: 1, high: 0 });
      island.append(element);
      observer.observe(element);
    }
    if (!active.size && next === captions.length) {
      island.remove();
      complete(results);
    }
  }

  const observer = new ResizeObserver((entries) => {
    for (const { target, contentRect } of entries) {
      const element = target as HTMLElement;
      const probe = active.get(element);
      if (!probe) continue;
      const { width, height } = contentRect;
      const laidOut = probe.candidate;
      if (laidOut !== undefined && width !== laidOut) continue;
      if (laidOut === undefined) probe.high = Math.ceil(width) + 2;
      let candidate = Math.floor((probe.low + probe.high) / 2);
      if (laidOut !== undefined || candidate === width) {
        const tested = laidOut ?? candidate;
        if (
          element.scrollWidth <= tested &&
          Math.round(height) <= lineHeight * probe.caption.lines
        ) {
          probe.high = tested;
        } else {
          probe.low = tested + 1;
        }
        candidate = Math.floor((probe.low + probe.high) / 2);
      }
      if (probe.low === probe.high) {
        results.set(probe.caption, probe.low + 2);
        finished.push(element);
      } else {
        probe.candidate = candidate;
        nextWidths.set(element, candidate);
      }
    }
    if (!frame) frame = requestAnimationFrame(write);
  });

  document.body.append(island);
  frame = requestAnimationFrame(write);
  return () => {
    observer.disconnect();
    cancelAnimationFrame(frame);
    island.remove();
  };
}
