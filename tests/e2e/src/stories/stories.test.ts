import AxeBuilder from "@axe-core/playwright";
import { expect, type Browser, type Page } from "@playwright/test";

import { checkStoryLayout } from "./layout-checks";
import {
  computerFrame,
  listStories,
  openStory,
  phoneFrame,
  settle,
  test,
  type Story,
  type Storybook,
} from "./storybooks";

const themes = ["light", "dark"] as const;
const stories = listStories();

for (const phone of [false, true]) {
  test.describe(phone ? "phone stories" : "stories", () => {
    test.use(phone ? phoneFrame : computerFrame);
    for (const story of stories.filter((entry) => entry.phone === phone)) {
      const directions = story.rightToLeft
        ? ([undefined, "rtl"] as const)
        : [undefined];
      for (const direction of directions) {
        for (const theme of themes) {
          test(`${story.book} ${story.id} renders cleanly when theme is ${theme}${direction ? " right-to-left" : ""}`, async ({
            browser,
            page,
            origin,
          }) => {
            if (story.shortPhone)
              await page.setViewportSize({ width: 390, height: 667 });
            await checkStory(browser, page, origin, story, theme, direction);
          });
        }
      }
    }
  });
}

async function checkStory(
  browser: Browser,
  page: Page,
  origin: string,
  story: Story,
  theme: (typeof themes)[number],
  direction?: "rtl",
) {
  const errors: string[] = [];
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(message.text());
  });
  page.on("pageerror", (error) => errors.push(error.message));

  await openStory(page, origin, story, theme, errors, direction);
  const storyGlobals = await page.evaluate(
    () =>
      (window as Storybook).__STORYBOOK_PREVIEW__?.currentRender?.story
        ?.storyGlobals,
  );
  // The viewport global does nothing in iframe.html, and not every phone story's name says "phone".
  if (!story.phone && storyGlobals?.viewport?.value === "phone") {
    const context = await browser.newContext({
      ...phoneFrame,
      permissions: ["clipboard-write"],
    });
    try {
      const phoneStory = { ...story, phone: true };
      const phonePage = await context.newPage();
      await checkStory(
        browser,
        phonePage,
        origin,
        phoneStory,
        theme,
        direction,
      );
    } finally {
      await context.close();
    }
    return;
  }

  await expect(page.locator("html")).toHaveAttribute(
    "dir",
    direction ?? storyGlobals?.direction ?? "ltr",
  );

  const overflow = await page.evaluate(() => {
    const root = document.scrollingElement ?? document.documentElement;
    return root.scrollWidth - root.clientWidth;
  });
  const layoutReport = await page.evaluate(() => {
    const excluded = ".sb-wrapper, #storybook-docs, #storybook-highlights-root";
    const width = document.documentElement.clientWidth || window.innerWidth;
    const height = document.documentElement.clientHeight || window.innerHeight;
    let words = 0;
    let left = width;
    let right = 0;
    const range = document.createRange();
    const walker = document.createTreeWalker(
      document.body,
      NodeFilter.SHOW_TEXT,
    );
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const parent = node.parentElement;
      if (!parent || parent.closest(excluded)) continue;
      if (
        !parent.checkVisibility({
          opacityProperty: true,
          visibilityProperty: true,
        })
      ) {
        continue;
      }
      const text = node.textContent ?? "";
      if (!text.trim()) continue;
      let clipLeft = 0;
      let clipTop = 0;
      let clipRight = width;
      let clipBottom = height;
      let clipped = false;
      for (let el: HTMLElement | null = parent; el; el = el.parentElement) {
        const style = getComputedStyle(el);
        if (
          /inset\(\s*50%/.test(style.clipPath) ||
          style.getPropertyValue("clip") === "rect(0px, 0px, 0px, 0px)"
        ) {
          clipped = true;
          break;
        }
        if (
          style.display !== "contents" &&
          (style.overflowX !== "visible" || style.overflowY !== "visible")
        ) {
          const rect = el.getBoundingClientRect();
          if (style.overflowX !== "visible") {
            clipLeft = Math.max(clipLeft, rect.left);
            clipRight = Math.min(clipRight, rect.right);
          }
          if (style.overflowY !== "visible") {
            clipTop = Math.max(clipTop, rect.top);
            clipBottom = Math.min(clipBottom, rect.bottom);
          }
          if (clipRight <= clipLeft || clipBottom <= clipTop) {
            clipped = true;
            break;
          }
        }
      }
      if (clipped) continue;
      for (const match of text.matchAll(/\S+/g)) {
        range.setStart(node, match.index);
        range.setEnd(node, match.index + match[0].length);
        let wordVisible = false;
        for (const rect of range.getClientRects()) {
          if (rect.width === 0 || rect.height === 0) continue;
          if (
            rect.right <= clipLeft ||
            rect.bottom <= clipTop ||
            rect.left >= clipRight ||
            rect.top >= clipBottom
          ) {
            continue;
          }
          wordVisible = true;
          left = Math.min(left, Math.max(clipLeft, rect.left));
          right = Math.max(right, Math.min(clipRight, rect.right));
        }
        if (wordVisible) words++;
      }
    }
    const balanceGap =
      right > left && width > 0
        ? Math.round((Math.abs(left - (width - right)) / width) * 100)
        : 0;
    const renderedTheme = document.documentElement.dataset.theme;
    return { words, balanceGap, renderedTheme };
  });
  console.log(
    `[design-report] ${story.book} ${story.id} (${layoutReport.renderedTheme ?? theme}, ${direction ?? storyGlobals?.direction ?? "ltr"}): words=${String(layoutReport.words)} balanceGapPct=${String(layoutReport.balanceGap)} overflowPx=${String(overflow)}`,
  );
  const violations = await scanStill(page);

  expect.soft(errors, "console and page errors").toEqual([]);
  expect.soft(overflow, "horizontal document overflow in px").toBe(0);
  expect
    .soft(
      violations.map((violation) => ({
        rule: violation.id,
        targets: violation.nodes.map((node) => node.target.join(" ")),
      })),
      "axe violations",
    )
    .toEqual([]);

  // Last, because it opens what the checks above read closed.
  if (theme === "light" && !direction) {
    await checkStoryLayout(page, origin, story, overflow);
  }
}

// A story that changes during a scan, as when a check finishes, shows axe colors mid-transition.
async function scanStill(page: Page) {
  for (let attempt = 1; ; attempt++) {
    await page.evaluate(() => {
      const state = window as {
        sweepChanged?: boolean;
        sweepWatch?: MutationObserver;
      };
      state.sweepChanged = false;
      state.sweepWatch = new MutationObserver(() => {
        state.sweepChanged = true;
      });
      state.sweepWatch.observe(document.body, {
        subtree: true,
        childList: true,
        attributes: true,
        characterData: true,
      });
    });
    // The Storybook accessibility panel's scope: the story's body without Storybook's nodes.
    const { violations } = await new AxeBuilder({ page })
      .include("body")
      .exclude(".sb-wrapper")
      .exclude("#storybook-docs")
      .exclude("#storybook-highlights-root")
      .disableRules(["region"])
      .analyze();
    const changed = await page.evaluate(() => {
      const state = window as {
        sweepChanged?: boolean;
        sweepWatch?: MutationObserver;
      };
      state.sweepWatch?.disconnect();
      return state.sweepChanged === true;
    });
    if (!changed || attempt === 3) return violations;
    await settle(page);
  }
}
