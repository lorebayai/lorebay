/** Marks the inline edges where a scrolling row hides items, for its fade. */
export function showScrollEdges(viewport: HTMLElement): void {
  const max = viewport.scrollWidth - viewport.clientWidth;
  const position = Math.abs(viewport.scrollLeft);
  viewport.toggleAttribute("data-fade-start", position > 1);
  viewport.toggleAttribute("data-fade-end", position < max - 1);
}

/** Scrolls a row until the item clears its faded edges. */
export function revealItem(
  viewport: HTMLElement,
  element: Element,
  smooth = false,
): void {
  const row = viewport.getBoundingClientRect();
  const item = element.getBoundingClientRect();
  const inset = Math.min(28, Math.max(0, (row.width - item.width) / 2));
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
