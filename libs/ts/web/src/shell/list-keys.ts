const dialogSelector = '[role="dialog"], [role="alertdialog"], dialog';
const pageSearchSelector =
  'main [data-section-search] input[type="search"][aria-label], main button[data-section-search]';
const defaultOpenerSelector = "a[href], button";
const selectedSelector =
  '[aria-current]:not([aria-current="false"]), [aria-pressed="true"], [data-selected]';

export function canReceiveFocus(
  element: HTMLElement | null | undefined,
): element is HTMLElement {
  return Boolean(
    element?.isConnected &&
    element.getClientRects().length > 0 &&
    !element.closest(
      "[hidden], [aria-hidden=true], [inert], :disabled, [aria-disabled=true]",
    ) &&
    getComputedStyle(element).visibility === "visible",
  );
}

export function listStep(index: number, key: string, length: number): number {
  if (length <= 0) return -1;
  if (key === "j") return Math.min(length - 1, Math.max(0, index + 1));
  if (key === "k") return Math.min(length - 1, Math.max(0, index - 1));
  return index;
}

export function findPageSearch(
  root: HTMLElement | null,
): HTMLInputElement | HTMLButtonElement | undefined {
  if (!root) return undefined;
  const visible = Array.from(
    root.querySelectorAll<HTMLInputElement | HTMLButtonElement>(
      pageSearchSelector,
    ),
  ).filter((node) => canReceiveFocus(node) && !node.closest(dialogSelector));
  return visible.find((node) => node instanceof HTMLInputElement) ?? visible[0];
}

export function focusPageSearch(
  root: HTMLElement | null,
  words?: string,
  onCancel?: (cancel: () => void) => void,
): boolean {
  const control = findPageSearch(root);
  if (!control) return false;
  control.focus({ preventScroll: true });
  if (control.ownerDocument.activeElement !== control) return false;
  control.scrollIntoView({ block: "nearest" });
  const trimmed = words?.trim();
  if (control instanceof HTMLInputElement) {
    if (trimmed) fillSearchInput(control, trimmed);
    else control.select();
    return true;
  }
  control.click();
  if (!trimmed || !root) return true;
  let canceled = false;
  let frame = 0;
  let tries = 0;
  const fillWhenReady = () => {
    if (canceled || !root.isConnected) return;
    const next = findPageSearch(root);
    if (next instanceof HTMLInputElement) {
      next.focus({ preventScroll: true });
      fillSearchInput(next, trimmed);
      return;
    }
    tries += 1;
    if (tries < 2) frame = requestAnimationFrame(fillWhenReady);
  };
  frame = requestAnimationFrame(fillWhenReady);
  onCancel?.(() => {
    canceled = true;
    cancelAnimationFrame(frame);
  });
  return true;
}

function fillSearchInput(input: HTMLInputElement, words: string) {
  const descriptor = Object.getOwnPropertyDescriptor(
    HTMLInputElement.prototype,
    "value",
  );
  if (!descriptor?.set) return;
  // A plain input.value assignment is invisible to React's onChange tracking.
  descriptor.set.call(input, words);
  input.dispatchEvent(new Event("input", { bubbles: true }));
  input.select();
}

function listEntries(list: HTMLElement) {
  const itemSelector = list.getAttribute("data-list-keys");
  if (!itemSelector) return [];
  const openerSelector =
    list.getAttribute("data-list-opener") ?? defaultOpenerSelector;
  const entries: { item: HTMLElement; target: HTMLElement }[] = [];
  for (const item of list.querySelectorAll<HTMLElement>(itemSelector)) {
    if (!canReceiveFocus(item)) continue;
    const target = item.matches(openerSelector)
      ? item
      : item.querySelector<HTMLElement>(openerSelector);
    if (!canReceiveFocus(target)) continue;
    entries.push({ item, target });
  }
  return entries;
}

export function moveListFocus(root: HTMLElement | null, key: string): boolean {
  if (!root || (key !== "j" && key !== "k")) return false;
  const lists = Array.from(
    root.querySelectorAll<HTMLElement>("main [data-list-keys]"),
  ).filter(
    (list) =>
      list.isConnected &&
      list.getClientRects().length > 0 &&
      !list.closest(
        `${dialogSelector}, [inert], [hidden], [aria-hidden=true]`,
      ) &&
      getComputedStyle(list).visibility === "visible",
  );
  if (!lists.length) return false;

  const active = root.ownerDocument.activeElement;
  const activeList =
    active instanceof HTMLElement
      ? lists.find((list) => list.contains(active))
      : undefined;
  const candidateLists = activeList ? [activeList] : [...lists].reverse();

  let picked: { item: HTMLElement; target: HTMLElement }[] = [];
  for (const list of candidateLists) {
    const entries = listEntries(list);
    if (entries.length) {
      picked = entries;
      break;
    }
  }
  if (!picked.length) return false;

  const focusedIndex =
    active instanceof HTMLElement
      ? picked.findIndex(({ item }) => item.contains(active))
      : -1;
  const selectedIndex =
    focusedIndex >= 0
      ? -1
      : picked.findIndex(
          ({ item }) =>
            item.matches(selectedSelector) ||
            item.querySelector(selectedSelector) !== null,
        );
  const index = focusedIndex >= 0 ? focusedIndex : selectedIndex;
  const nextIndex = listStep(index, key, picked.length);
  if (focusedIndex >= 0 && nextIndex === focusedIndex) return true;
  const next = picked[nextIndex];
  if (!next) return false;
  if (root.ownerDocument.activeElement === next.target) return true;
  next.target.focus({ preventScroll: true });
  if (next.target.ownerDocument.activeElement !== next.target) return false;
  next.item.scrollIntoView({ block: "nearest" });
  return true;
}
