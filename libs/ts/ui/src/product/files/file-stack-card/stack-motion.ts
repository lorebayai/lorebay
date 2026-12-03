const stagger = [0, 30, 55, 80, 100, 120, 140, 160];
const resting = { transform: "none", opacity: 1 };

function duration(styles: CSSStyleDeclaration, token: string) {
  return Number.parseFloat(styles.getPropertyValue(token));
}

function shift(x: number, y: number) {
  return `translate(${String(x)}px, ${String(y)}px)`;
}

export function motionAllowed(card: HTMLElement) {
  return (
    !card.closest('[data-motion="reduce"]') &&
    !window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

export function animateNeighbors(elements: Element[], before: DOMRect[]) {
  const styles = getComputedStyle(document.documentElement);
  return elements.flatMap((element, index) => {
    const previous = before[index];
    if (!previous) return [];
    const after = element.getBoundingClientRect();
    const x = previous.left - after.left;
    const y = previous.top - after.top;
    if (Math.abs(x) < 1 && Math.abs(y) < 1) return [];

    return element.animate(
      [{ transform: shift(x, y) }, { transform: "none" }],
      {
        duration: duration(styles, "--duration-slow"),
        easing: styles.getPropertyValue("--easing-out").trim(),
      },
    );
  });
}

export function animateFiles(
  grid: Element | null | undefined,
  pile: DOMRect,
  opening: boolean,
  prior: Keyframe[],
) {
  const styles = getComputedStyle(document.documentElement);
  const timings = {
    duration: duration(
      styles,
      opening ? "--duration-slow" : "--duration-popover",
    ),
    easing: styles
      .getPropertyValue(
        opening ? "--easing-out" : "--file-stack-card-return-size",
      )
      .trim(),
  };

  return Array.from(grid?.children ?? [], (element, index) => {
    const tile = element.getBoundingClientRect();
    const hidden = {
      transform: `${shift(pile.left - tile.left, pile.top - tile.top)} scale(${String(pile.width / tile.width)})`,
      opacity: 0,
    };
    const position = prior[index];
    return element.animate(
      opening ? [position ?? hidden, resting] : [position ?? resting, hidden],
      {
        ...timings,
        delay: opening ? stagger[Math.min(index, stagger.length - 1)] : 0,
        fill: opening ? "backwards" : "forwards",
      },
    );
  });
}
