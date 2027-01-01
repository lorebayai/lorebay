import { useEffect } from "react";

export const OPEN_MOBILE_SEARCH_EVENT = "lorebay:open-mobile-search";

function isVisible(el: HTMLElement): boolean {
  if (el.offsetParent === null) return false;
  const rect = el.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0;
}

function isEditableTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  if (target.isContentEditable) return true;
  return Boolean(target.closest("[contenteditable='true']"));
}

export function findVisibleSearchInput(): HTMLInputElement | null {
  const inputs = document.querySelectorAll<HTMLInputElement>(
    "input.navbar__search-input",
  );
  for (const input of inputs) {
    if (isVisible(input)) return input;
  }
  return null;
}

export function triggerManualSearch(): void {
  const inlineHomeInput = document.querySelector<HTMLInputElement>(
    "[data-manual-home-search] input.navbar__search-input",
  );
  if (inlineHomeInput && isVisible(inlineHomeInput)) {
    inlineHomeInput.scrollIntoView({ behavior: "auto", block: "center" });
    inlineHomeInput.focus();
    return;
  }

  const visibleInput = findVisibleSearchInput();
  if (visibleInput) {
    visibleInput.focus();
    return;
  }

  window.dispatchEvent(new CustomEvent(OPEN_MOBILE_SEARCH_EVENT));
}

export default function SearchShortcut(): null {
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        event.key !== "/" ||
        event.ctrlKey ||
        event.metaKey ||
        event.altKey ||
        event.isComposing ||
        event.repeat
      ) {
        return;
      }
      if (isEditableTarget(event.target)) return;
      event.preventDefault();
      triggerManualSearch();
    };
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  return null;
}
