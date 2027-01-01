import { expect, test, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { join } from "node:path";

import { openStory, settle, type Story } from "./storybooks";

type LayoutCheck =
  | "overflow"
  | "corner-squeezed"
  | "scroll-slice"
  | "footer-buttons"
  | "zero-row";

type Offender = { check: LayoutCheck; key: string; detail: string };

type LayoutFault = {
  state: string;
  check: LayoutCheck;
  details: string[];
};

type KnownFault = {
  book: string;
  id: string;
  state: string;
  check: LayoutCheck;
};

// Storybook's own frame and the panels that drive a sample story are not the product.
const harness = {
  selector:
    '.sb-wrapper, #storybook-docs, #storybook-highlights-root, [aria-label="Preview controls"]',
  summary: "^(Preview controls|Unsubscribe story controls)$",
};

const known = JSON.parse(
  readFileSync(join(import.meta.dirname, "layout-baseline.json"), "utf8"),
) as KnownFault[];

/** Fails on a fault that `layout-baseline.json` does not list, and names listed ones that are gone. */
export async function checkStoryLayout(
  page: Page,
  origin: string,
  story: Story,
  overflow: number,
) {
  // Up to eight opens, each measured, come on top of the sweep's other checks; 0 means no limit.
  const { timeout } = test.info();
  if (timeout > 0) test.setTimeout(timeout + 30_000);
  const faults = await findLayoutFaults(page, origin, story, overflow);
  const listed = new Set(
    known
      .filter((entry) => entry.book === story.book && entry.id === story.id)
      .map((entry) => `${entry.check} [${entry.state}]`),
  );
  const unlisted = faults.filter(
    (fault) => !listed.delete(`${fault.check} [${fault.state}]`),
  );
  for (const entry of listed) {
    console.log(`[layout-baseline] stale: ${story.book} ${story.id} ${entry}`);
  }
  expect
    .soft(
      unlisted.map(
        ({ check, state, details }) =>
          `[layout:${check}] ${story.book} ${story.id} [${state}]: ${details.join("; ")}`,
      ),
      "new layout faults",
    )
    .toEqual([]);
}

/** Measures the open story, then each disclosure and menu it opens; `overflow` is that of the first render. */
async function findLayoutFaults(
  page: Page,
  origin: string,
  story: Story,
  overflow: number,
): Promise<LayoutFault[]> {
  const faults: LayoutFault[] = [];
  // What the page shows as it opens, and each scroller once found, is listed only once.
  const lasting = new Set<string>();
  const record = (
    state: string,
    offenders: Offender[],
    before: Offender[] = [],
  ) => {
    const old = new Set([...lasting, ...before.map(identity)]);
    const fresh = offenders.filter((offender) => !old.has(identity(offender)));
    for (const offender of fresh) {
      // A scroller's key names one element, unlike a line of text another popup may repeat.
      if (state === "open" || offender.check === "scroll-slice") {
        lasting.add(identity(offender));
      }
    }
    for (const check of new Set(fresh.map((offender) => offender.check))) {
      const details = fresh
        .filter((offender) => offender.check === check)
        .map((offender) => offender.detail);
      faults.push({ state, check, details: details.slice(0, 5) });
    }
  };
  const scope = {
    harness,
    corner:
      story.book === "web" &&
      !story.phone &&
      story.title !== "Shell/App shell" &&
      !/\b(loading|skeleton)\b/i.test(`${story.name} ${story.id}`),
    slice: !/^Product\/Files\/FilePreview(\/|$)/.test(story.title),
  };

  await settle(page);
  const initial = await page.evaluate(measureLayout, scope);
  // The sweep's own assertion reports overflow on the first render.
  if (overflow > 0) lasting.add("overflow document");
  record("open", initial);
  // Opening can scroll the page, and an empty corner is a fault of the page as it opens.
  const opened = { ...scope, corner: false };

  const url = page.url();
  const shell = /^(Blocks\/)?Shell\//i.test(story.title);
  const discovery = { harness, shell };
  const triggers = await page.evaluate(tagTriggers, discovery);
  for (const [index, trigger] of triggers.entries()) {
    const target = page.locator(`[data-layout-trigger="${String(index)}"]`);
    // A click would wait out its timeout on what an opened layer covers or the story replaced.
    if ((await target.count()) === 0 || !(await target.evaluate(reachable))) {
      continue;
    }
    // Scrolling to the trigger moves lines to new edges, so compare with what shows now.
    await settle(page);
    const before = await page.evaluate(measureLayout, opened);
    const popups = await page.evaluate(countPopups);
    // An earlier open can leave a trigger that never takes a click.
    const clicked = await target.click({ timeout: 5_000 }).then(
      () => true,
      () => false,
    );
    if (!clicked) continue;
    if (page.url() !== url) {
      await openStory(page, origin, story, "light", []);
      await page.evaluate(tagTriggers, discovery);
      continue;
    }
    await settle(page);
    record(trigger.state, await page.evaluate(measureLayout, opened), before);
    if ((await page.evaluate(countPopups)) > popups) {
      await page.keyboard.press("Escape");
      await settle(page);
    }
  }
  return faults;
}

function identity({ check, key }: Offender) {
  return `${check} ${key}`;
}

function reachable(element: Element) {
  if (element.matches(':disabled, [aria-disabled="true"]')) return false;
  element.scrollIntoView({ block: "nearest", inline: "nearest" });
  const rect = element.getBoundingClientRect();
  const hit = document.elementFromPoint(
    rect.left + rect.width / 2,
    rect.top + rect.height / 2,
  );
  return element.contains(hit);
}

function countPopups() {
  return [
    ...document.querySelectorAll(
      '[role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]',
    ),
  ].filter((popup) =>
    popup.checkVisibility({
      opacityProperty: true,
      visibilityProperty: true,
    }),
  ).length;
}

/** Marks up to 8 things to open, "See …" lines and details first, and names the state each leads to. */
function tagTriggers({
  harness,
  shell,
}: {
  harness: { selector: string; summary: string };
  shell: boolean;
}) {
  const shown = (element: Element) => {
    const rect = element.getBoundingClientRect();
    const panel = element
      .closest("details")
      ?.querySelector(":scope > summary")?.textContent;
    return (
      !element.closest(`${harness.selector}, [inert]`) &&
      !new RegExp(harness.summary, "i").test(panel?.trim() ?? "") &&
      rect.width > 1 &&
      rect.height > 1 &&
      element.checkVisibility({
        opacityProperty: true,
        visibilityProperty: true,
      })
    );
  };
  for (const old of document.querySelectorAll("[data-layout-trigger]")) {
    old.removeAttribute("data-layout-trigger");
  }
  const dialog = [
    ...document.querySelectorAll('[role="dialog"], [role="alertdialog"]'),
  ]
    .filter(shown)
    .at(-1);
  const scope = dialog ?? document.body;
  const main = document.querySelector("main");
  // A page's own rail switches org and space on every story; the shell's stories cover those menus.
  const skipRails = !shell && !dialog && !!main && shown(main);
  const found = new Map<HTMLElement, string>();
  const add = (element: HTMLElement, kind: string) => {
    if (found.has(element) || !shown(element)) return;
    if (element.matches(':disabled, [aria-disabled="true"]')) return;
    const href = element.matches("a") ? element.getAttribute("href") : null;
    if (href && !href.startsWith("#")) return;
    const label =
      element.innerText.trim() || (element.getAttribute("aria-label") ?? "");
    if (
      skipRails &&
      !element.closest("main") &&
      element.closest("aside, nav") &&
      !/\b(more|display|filter|actions|options|sort)\b/i.test(label)
    ) {
      return;
    }
    found.set(element, kind);
  };

  for (const element of scope.querySelectorAll<HTMLElement>(
    'button, [role="button"], summary',
  )) {
    const text = element.innerText.trim().replace(/\s+/g, " ");
    const opened =
      element.getAttribute("aria-expanded") === "true" ||
      (element.matches("summary") && !!element.closest("details")?.open);
    if (
      !opened &&
      /^(See\s|Show\s+(\d+\s+)?more|Show\s+details|Show\s+the\s+rest|What\s+it\s+does|What\s+exactly|Details\b)/i.test(
        text,
      )
    ) {
      add(element, "see");
    }
  }
  for (const element of scope.querySelectorAll<HTMLElement>(
    "details:not([open]) > summary",
  )) {
    add(element, "details");
  }
  for (const element of scope.querySelectorAll<HTMLElement>(
    '[aria-expanded="false"]',
  )) {
    const popup = element.getAttribute("aria-haspopup");
    add(element, popup === "true" ? "menu" : (popup ?? "expanded"));
  }

  const perLabel = new Map<string, number>();
  const states = new Map<string, number>();
  const triggers: { state: string }[] = [];
  for (const [element, kind] of found) {
    if (triggers.length === 8) break;
    const label = (
      element.innerText.trim() ||
      (element.getAttribute("aria-label") ?? element.title)
    )
      // Direction isolates are invisible, and no one could type them into the baseline.
      .replace(/[\u200e\u200f\u2066-\u2069]/g, "")
      .toLowerCase()
      .replace(/\s+/g, " ")
      .trim();
    // Rows repeat one label; a few of them show what all of them show.
    const family = label.replace(/\d+/g, "#");
    const count = perLabel.get(family) ?? 0;
    if (count >= (kind === "see" ? 4 : 2)) continue;
    perLabel.set(family, count + 1);
    const state = `${kind}:${label.slice(0, 60)}`;
    const repeat = (states.get(state) ?? 0) + 1;
    states.set(state, repeat);
    element.setAttribute("data-layout-trigger", String(triggers.length));
    triggers.push({
      state: repeat > 1 ? `${state} #${String(repeat)}` : state,
    });
  }
  return triggers;
}

function measureLayout({
  harness,
  corner,
  slice,
}: {
  harness: { selector: string; summary: string };
  corner: boolean;
  slice: boolean;
}) {
  const width = document.documentElement.clientWidth;
  const height = document.documentElement.clientHeight;
  const range = document.createRange();
  const options = '[role="listbox"], [data-slot="combobox-content"]';
  const popups = '[role="dialog"], [role="alertdialog"]';

  // What is left of the page after an element's clipping ancestors, or null when they hide it.
  const clipBox = (element: Element) => {
    const box = {
      left: -Infinity,
      top: -Infinity,
      right: Infinity,
      bottom: Infinity,
    };
    for (
      let current: Element | null = element;
      current && current !== document.body;
      current = current.parentElement
    ) {
      const style = getComputedStyle(current);
      if (
        /inset\(\s*50%/.test(style.clipPath) ||
        style.getPropertyValue("clip") === "rect(0px, 0px, 0px, 0px)"
      ) {
        return null;
      }
      if (style.display === "contents") continue;
      const rect = current.getBoundingClientRect();
      if (style.overflowX !== "visible") {
        box.left = Math.max(box.left, rect.left);
        box.right = Math.min(box.right, rect.right);
      }
      if (style.overflowY !== "visible") {
        box.top = Math.max(box.top, rect.top);
        box.bottom = Math.min(box.bottom, rect.bottom);
      }
      if (box.right <= box.left || box.bottom <= box.top) return null;
    }
    return box;
  };
  const shown = (element: Element) => {
    const panel = element
      .closest("details")
      ?.querySelector(":scope > summary")?.textContent;
    return (
      !element.closest(harness.selector) &&
      !new RegExp(harness.summary, "i").test(panel?.trim() ?? "") &&
      element.checkVisibility({
        opacityProperty: true,
        visibilityProperty: true,
      }) &&
      clipBox(element) !== null
    );
  };
  const boxed = (element: Element) => {
    const rect = element.getBoundingClientRect();
    return rect.width > 0.5 && rect.height > 0.5 && shown(element);
  };
  const textNodes = (root: Element) => {
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const nodes: { node: Node; parent: Element; text: string }[] = [];
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const parent = node.parentElement;
      const text = node.textContent ?? "";
      if (parent && text.trim() && shown(parent)) {
        nodes.push({ node, parent, text });
      }
    }
    return nodes;
  };
  const tidy = (text: string) => text.trim().replace(/\s+/g, " ").slice(0, 80);

  function overflow(): Offender[] {
    const root = document.scrollingElement ?? document.documentElement;
    const extra = root.scrollWidth - root.clientWidth;
    return extra > 0
      ? [
          {
            check: "overflow",
            key: "document",
            detail: `overflowPx=${String(extra)}`,
          },
        ]
      : [];
  }

  function cornerSqueezed(): Offender[] {
    const modal = [...document.querySelectorAll(popups)].some((dialog) => {
      const rect = dialog.getBoundingClientRect();
      return rect.width >= 150 && rect.height >= 60 && shown(dialog);
    });
    const main = [...document.querySelectorAll("main")].find(boxed);
    const frame = main?.getBoundingClientRect();
    if (
      !corner ||
      modal ||
      !main ||
      !frame ||
      frame.width < 200 ||
      frame.height < 100
    ) {
      return [];
    }
    const view = {
      left: Math.max(0, frame.left),
      top: Math.max(0, frame.top),
      right: Math.min(width, frame.right),
      bottom: Math.min(height, frame.bottom),
    };
    const viewWidth = Math.max(1, view.right - view.left);
    const viewHeight = Math.max(1, view.bottom - view.top);
    let words = 0;
    let left = Infinity;
    let right = -Infinity;
    let bottom = -Infinity;
    // Grows the content's box by what shows of a rectangle.
    const add = (element: Element, rect: DOMRect) => {
      const clip = clipBox(element);
      if (!clip || rect.width <= 0.5 || rect.height <= 0.5) return false;
      const x1 = Math.max(rect.left, clip.left, 0);
      const x2 = Math.min(rect.right, clip.right, width);
      const y2 = Math.min(rect.bottom, clip.bottom, height);
      if (x2 <= x1 || y2 <= Math.max(rect.top, clip.top, 0)) return false;
      left = Math.min(left, x1);
      right = Math.max(right, x2);
      bottom = Math.max(bottom, y2);
      return true;
    };
    for (const { node, parent, text } of textNodes(main)) {
      for (const match of text.matchAll(/\S+/g)) {
        range.setStart(node, match.index);
        range.setEnd(node, match.index + match[0].length);
        const rects = [...range.getClientRects()];
        if (rects.filter((rect) => add(parent, rect)).length) words++;
      }
    }
    for (const element of main.querySelectorAll(
      'img, svg, canvas, input:not([type="hidden"]), textarea, select, button, [role="progressbar"], [role="meter"], [role="switch"]',
    )) {
      const rect = element.getBoundingClientRect();
      const backdrop =
        rect.width > viewWidth * 0.99 && rect.height > viewHeight * 0.99;
      if (!backdrop && boxed(element)) add(element, rect);
    }
    const contentWidth = ((right - left) / viewWidth) * 100;
    const emptyLeft = (Math.max(0, left - view.left) / viewWidth) * 100;
    const emptyRight = (Math.max(0, view.right - right) / viewWidth) * 100;
    const emptyBelow = (Math.max(0, view.bottom - bottom) / viewHeight) * 100;
    const squeezed =
      emptyRight - emptyLeft > 20 &&
      ((words >= 4 && emptyBelow > 66 && contentWidth < 60) ||
        (words >= 8 && contentWidth < 55));
    const pct = (value: number) => String(Math.round(value));
    return squeezed
      ? [
          {
            check: "corner-squeezed",
            key: "main",
            detail: `words=${String(words)} contentWidthPct=${pct(contentWidth)} emptyLeftPct=${pct(emptyLeft)} emptyRightPct=${pct(emptyRight)} emptyBelowPct=${pct(emptyBelow)}`,
          },
        ]
      : [];
  }

  function scrollSlice(): Offender[] {
    const offenders: Offender[] = [];
    if (!slice) return offenders;
    for (const element of document.body.querySelectorAll<HTMLElement>("*")) {
      if (
        element.clientHeight <= 16 ||
        element.scrollHeight <= element.clientHeight + 4
      ) {
        continue;
      }
      const style = getComputedStyle(element);
      const clamp = style.getPropertyValue("-webkit-line-clamp");
      const edge = element.getBoundingClientRect();
      if (
        !/auto|scroll/.test(style.overflowY) ||
        !["", "none", "0"].includes(clamp) ||
        style.maskImage !== "none" ||
        edge.height >= height * 0.95 ||
        // A page's own scroll cuts whichever line stands at its edge.
        element.tagName === "MAIN" ||
        element.querySelector(":scope > main") ||
        // A document reader and a list of options scroll through lines by design.
        element.closest(options) ||
        element.querySelector(`${options}, [role="document"]`) ||
        !boxed(element)
      ) {
        continue;
      }
      const cut = textNodes(element).find(({ node }) => {
        range.selectNodeContents(node);
        return [...range.getClientRects()].some(
          (line) =>
            line.height >= 8 &&
            line.width >= 4 &&
            line.right > edge.left &&
            line.left < edge.right &&
            line.top < edge.bottom - 2 &&
            line.bottom > edge.bottom + 2.5,
        );
      });
      if (cut) {
        // Two menus share their classes, so each scroller carries a mark of its own.
        element.dataset.layoutScroller ??= String(Math.random());
        offenders.push({
          check: "scroll-slice",
          // The line at the edge changes as content grows; the container is the fault.
          key: element.dataset.layoutScroller,
          detail: `${element.tagName.toLowerCase()} +${String(element.scrollHeight - element.clientHeight)}px cuts "${tidy(cut.text)}"`,
        });
      }
    }
    return offenders;
  }

  function footerButtons(): Offender[] {
    const rows = new Map<Element, { label: string; rect: DOMRect }[]>();
    for (const button of document.querySelectorAll<HTMLElement>(
      'button, [role="button"], a',
    )) {
      const style = getComputedStyle(button);
      const rect = button.getBoundingClientRect();
      const label = tidy(button.innerText);
      const plainLink =
        button.matches("a") &&
        style.backgroundColor === "rgba(0, 0, 0, 0)" &&
        style.borderTopStyle === "none";
      if (
        !label ||
        plainLink ||
        rect.height < 22 ||
        rect.height > 72 ||
        !button.closest(`${popups}, form`) ||
        button.closest(
          'header, nav, [role="toolbar"], [role="tablist"], [role="radiogroup"]',
        ) ||
        button.matches(
          '[aria-pressed], [role="tab"], [role="switch"], [role="menuitem"], [role="option"]',
        ) ||
        !boxed(button)
      ) {
        continue;
      }
      let parent = button.parentElement;
      while (parent && getComputedStyle(parent).display === "contents") {
        parent = parent.parentElement;
      }
      if (parent) {
        rows.set(parent, [...(rows.get(parent) ?? []), { label, rect }]);
      }
    }
    return [...rows].flatMap(([parent, buttons]): Offender[] => {
      buttons.sort((a, b) => a.rect.left - b.rect.left);
      const first = buttons[0];
      const last = buttons.at(-1);
      // Text beside the buttons makes them part of a sentence or an input row, not a footer.
      const inline = [...parent.childNodes].some(
        (node) =>
          node.nodeType === Node.TEXT_NODE && !!node.textContent?.trim(),
      );
      if (!first || !last || inline) return [];
      const oneRow = buttons.every(
        ({ rect }, index) =>
          Math.abs(rect.top - first.rect.top) < 16 &&
          rect.left - (buttons[index - 1]?.rect.right ?? rect.left) <= 48,
      );
      if (buttons.length < 2 || buttons.length > 4 || !oneRow) return [];
      const style = getComputedStyle(parent);
      const bounds = parent.getBoundingClientRect();
      const innerLeft = bounds.left + parseFloat(style.paddingLeft);
      const innerRight = bounds.right - parseFloat(style.paddingRight);
      const inner = Math.max(1, innerRight - innerLeft);
      const widths = buttons.map(({ rect }) => Math.round(rect.width));
      const widthDiff = Math.max(...widths) - Math.min(...widths);
      const fill = ((last.rect.right - first.rect.left) / inner) * 100;
      const gaps = [first.rect.left - innerLeft, innerRight - last.rect.right];
      // Buttons hang when they sit at the start of the line, which is the right in RTL.
      const [startGap = 0, endGap = 0] =
        style.direction === "rtl" ? gaps.reverse() : gaps;
      const slack = (endGap / inner) * 100;
      const hangs = fill < 75 && slack > 25 && startGap < 20;
      if (widthDiff <= 6 && !hangs) return [];
      const labels = buttons.map(({ label }) => label).join(" | ");
      return [
        {
          check: "footer-buttons",
          key: labels,
          detail: `"${labels}" widths=${widths.join(",")} widthDiff=${String(widthDiff)} groupFillPct=${String(Math.round(fill))} endSlackPct=${String(Math.round(slack))}`,
        },
      ];
    });
  }

  function zeroRows(): Offender[] {
    // A line ends at a break and at the edge of a box; only inline elements continue it.
    const lines = new Map<Element, string>();
    const walker = document.createTreeWalker(
      document.body,
      NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT,
    );
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const parent = node.parentElement;
      const broken = node.nodeName === "BR";
      if (
        !parent ||
        (node.nodeType !== Node.TEXT_NODE && !broken) ||
        parent.closest("pre, code, kbd") ||
        !shown(parent)
      ) {
        continue;
      }
      let block: Element = parent;
      while (
        block.parentElement &&
        /^(inline|contents)$/.test(getComputedStyle(block).display)
      ) {
        block = block.parentElement;
      }
      let text = broken ? "\n" : (node.textContent ?? "");
      // A newline in the source shows as a space unless the style keeps it.
      if (
        !broken &&
        !/^(pre|break-spaces)/.test(getComputedStyle(parent).whiteSpace)
      ) {
        text = text.replace(/\n/g, " ");
      }
      lines.set(block, `${lines.get(block) ?? ""}${text}`);
    }
    const rows = [...lines.values()].flatMap((text) => text.split("\n"));
    return rows.map(tidy).flatMap((line): Offender[] =>
      // Zero of a total, a selection or a unit, and these two headlines, are answers, not empty rows.
      /^0\s+[A-Za-z]/.test(line) &&
      !/^0\s+of\s+\d/i.test(line) &&
      !/^0\s+selected\b/i.test(line) &&
      !/^0\s+(B|KB|MB|GB|TB|ms|s|min|h)\b/.test(line) &&
      !/^0\s+returned or failed in 30 days\b/i.test(line) &&
      !/^0\s+to review\.(\s*Nothing waits on you\.)?$/i.test(line)
        ? [{ check: "zero-row", key: line, detail: `"${line}"` }]
        : [],
    );
  }

  return [
    ...overflow(),
    ...cornerSqueezed(),
    ...scrollSlice(),
    ...footerButtons(),
    ...zeroRows(),
  ];
}
