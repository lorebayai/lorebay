/** Marks the inline edges where a scrolling row hides items, for its fade. */
export function showScrollEdges(viewport: HTMLElement): void {
  const max = viewport.scrollWidth - viewport.clientWidth;
  const position = Math.abs(viewport.scrollLeft);
  viewport.toggleAttribute("data-fade-start", position > 1);
  viewport.toggleAttribute("data-fade-end", position < max - 1);
}

/** Marks the block edges where a vertical scroll box clips content, for its fade. */
export function showBlockScrollEdges(viewport: HTMLElement): void {
  const max = viewport.scrollHeight - viewport.clientHeight;
  const position = viewport.scrollTop;
  viewport.toggleAttribute("data-fade-before", position > 2);
  viewport.toggleAttribute("data-fade-after", position < max - 2);
}

/** Keeps vertical scroll-edge fade attributes synced across scroll and content resize. */
export function observeBlockScrollEdges(viewport: HTMLElement): () => void {
  const update = () => {
    showBlockScrollEdges(viewport);
  };
  update();
  viewport.addEventListener("scroll", update, { passive: true });
  viewport.addEventListener("animationend", update);
  viewport.addEventListener("animationcancel", update);
  const observer = new ResizeObserver(update);
  observer.observe(viewport);
  for (const child of viewport.children) observer.observe(child);
  const mutations = new MutationObserver(() => {
    observer.disconnect();
    observer.observe(viewport);
    for (const child of viewport.children) observer.observe(child);
    update();
  });
  mutations.observe(viewport, { childList: true });
  return () => {
    viewport.removeEventListener("scroll", update);
    viewport.removeEventListener("animationend", update);
    viewport.removeEventListener("animationcancel", update);
    observer.disconnect();
    mutations.disconnect();
  };
}

/** Scrolls a row until the item clears its faded edges. */
export function revealItem(
  viewport: HTMLElement,
  element: Element,
  smooth = false,
  minInset = 28,
): void {
  const row = viewport.getBoundingClientRect();
  const item = element.getBoundingClientRect();
  const inset = Math.min(minInset, Math.max(0, (row.width - item.width) / 2));
  const dx =
    item.left < row.left + inset
      ? item.left - row.left - inset
      : Math.max(0, item.right - row.right + inset);

  viewport.scrollBy({
    left: dx,
    behavior:
      smooth &&
      document.documentElement.dataset.motion !== "reduce" &&
      !window.matchMedia("(prefers-reduced-motion: reduce)").matches
        ? "smooth"
        : "instant",
  });
}
