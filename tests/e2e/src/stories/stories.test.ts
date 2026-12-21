import AxeBuilder from "@axe-core/playwright";
import {
  expect,
  test as base,
  type Browser,
  type Page,
} from "@playwright/test";

import { listStories, serveStorybooks, type Story } from "./storybooks";

const test = base.extend<object, { origin: string }>({
  origin: [
    async ({}, use) => {
      const server = await serveStorybooks();
      await use(server.origin);
      await server.close();
    },
    { scope: "worker" },
  ],
});

type Storybook = {
  __STORYBOOK_PREVIEW__?: {
    currentRender?: {
      phase?: string;
      story?: {
        storyGlobals: { viewport?: { value?: string }; direction?: string };
      };
    };
  };
};

const themes = ["light", "dark"] as const;
const phoneFrame = { viewport: { width: 375, height: 812 }, hasTouch: true };
const stories = listStories();

for (const phone of [false, true]) {
  test.describe(phone ? "phone stories" : "stories", () => {
    test.use(phone ? phoneFrame : { viewport: { width: 1280, height: 800 } });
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

async function openStory(
  page: Page,
  origin: string,
  story: Story,
  theme: (typeof themes)[number],
  errors: string[],
  direction?: "rtl",
) {
  await page.emulateMedia({ colorScheme: theme });
  const query = new URLSearchParams({
    id: story.id,
    viewMode: "story",
    globals: `theme:${theme}${direction ? ";direction:rtl" : ""}`,
  });
  await page.goto(`${origin}/${story.book}/iframe.html?${query.toString()}`);
  await page.waitForFunction(() => {
    const preview = (window as Storybook).__STORYBOOK_PREVIEW__;
    const classes = document.body.classList;
    return (
      preview?.currentRender?.phase === "finished" ||
      classes.contains("sb-show-errordisplay") ||
      classes.contains("sb-show-nopreview")
    );
  });
  await expect(
    page.locator("body"),
    `story rendered${errors.length ? `: ${errors.join("; ")}` : ""}`,
  ).toHaveClass(/sb-show-main/);
  await settle(page);
}

async function settle(page: Page) {
  await page.evaluate(async () => {
    await document.fonts.ready;
    const frame = () =>
      new Promise((done) =>
        requestAnimationFrame(() => requestAnimationFrame(done)),
      );
    const deadline = performance.now() + 5000;
    let quiet = 0;
    while (quiet < 2 && performance.now() < deadline) {
      const running = document.getAnimations().filter((animation) => {
        const timing = animation.effect?.getComputedTiming();
        return (
          animation.playState === "running" &&
          timing?.iterations !== Infinity &&
          Number.isFinite(timing?.endTime)
        );
      });
      quiet = running.length ? 0 : quiet + 1;
      await Promise.race([
        Promise.all(
          running.map((animation) => animation.finished.catch(() => undefined)),
        ),
        new Promise((done) => setTimeout(done, 250)),
      ]);
      await frame();
    }
  });
}
