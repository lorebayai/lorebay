import { expect, type Locator, type Page } from "@playwright/test";

import { listStories, openStory, test } from "./storybooks";

type Part = {
  name: string;
  story: string;
  phone?: boolean;
  element: (page: Page) => Locator;
  prepare?: (page: Page) => Promise<void>;
  facesRight: (element: Element) => boolean;
};

const mirrored = (element: Element) => {
  const { scale, transform } = getComputedStyle(element);
  return (
    (scale === "none" ? 1 : parseFloat(scale)) * new DOMMatrix(transform).a < 0
  );
};
const translated = (element: Element) =>
  new DOMMatrix(getComputedStyle(element).transform).e < 0;

const parts: Part[] = [
  {
    name: "chevron",
    story: "patterns-breadcrumb--wide",
    element: (page) => page.locator('[class*="_separator_"]').first(),
    facesRight: mirrored,
  },
  {
    name: "back icon",
    story: "patterns-settingslayout--phone-drill-down",
    phone: true,
    element: (page) => page.locator('[class*="_backIcon_"]'),
    facesRight: mirrored,
  },
  {
    name: "edge fade",
    story: "primitives-tabs--on-phone",
    phone: true,
    element: (page) => page.locator('[class*="_viewport_"][data-fade-end]'),
    facesRight: (element) => {
      const mask = getComputedStyle(element).maskImage.replace(
        /\b(?:rgba?|oklch|oklab|color|lab|lch|hsla?)\([^)]*\)/g,
        "color",
      );
      const stops = mask.slice(mask.indexOf("(") + 1, -1).split(",");
      const angle = stops[0]?.trim();
      const forward = angle === "to right" || angle === "90deg";
      const reverse = ["to left", "-90deg", "270deg"].includes(angle ?? "");
      const start = Number(stops[2]?.match(/ ([\d.]+)px\s*$/)?.[1]);
      const end = stops[3]?.trim().endsWith(" 100%")
        ? 0
        : Number(stops[3]?.match(/calc\(100% - ([\d.]+)px\)/)?.[1]);
      if (
        (!forward && !reverse) ||
        !Number.isFinite(start + end) ||
        start === end
      )
        throw new Error(`Expected a one-sided edge fade: ${mask}`);
      return (reverse ? end - start : start - end) > 0;
    },
  },
  {
    name: "switch",
    story: "primitives-switch--native-states",
    element: (page) =>
      page.locator('[data-slot="switch-thumb"][data-checked]').first(),
    facesRight: translated,
  },
  {
    name: "progress bar",
    story: "primitives-toast--desktop-stack",
    prepare: async (page) => {
      await page
        .getByRole("button", { name: "Link copied", exact: true })
        .click();
    },
    element: (page) => page.locator('[class*="_progress_"]'),
    facesRight: (element) => {
      const style = getComputedStyle(element);
      return parseFloat(style.transformOrigin) > parseFloat(style.width) / 2;
    },
  },
  {
    name: "sheet motion",
    story: "patterns-sidepanel--phone-list",
    phone: true,
    element: (page) => page.locator('[class*="_pushPanel_"]'),
    facesRight: translated,
  },
];

async function setLanguage(page: Page, language: "en" | "ar") {
  // The Direction decorator also sets lang on its contents wrapper.
  await page.locator("[lang]").evaluateAll((elements, lang) => {
    for (const element of elements) element.setAttribute("lang", lang);
  }, language);
}

const stories = listStories();
for (const part of parts) {
  test.describe(part.name, () => {
    test.use(
      part.phone
        ? { viewport: { width: 375, height: 812 }, hasTouch: true }
        : { viewport: { width: 1280, height: 800 } },
    );

    test("faces the dir direction whatever lang says", async ({
      page,
      origin,
    }) => {
      const story = stories.find(
        (entry) => entry.book === "ui" && entry.id === part.story,
      );
      expect(story, "built story exists").toBeDefined();
      if (!story) throw new Error(`Missing story: ${part.story}`);
      for (const direction of ["ltr", "rtl"] as const) {
        await openStory(
          page,
          origin,
          story,
          "light",
          [],
          direction === "rtl" ? "rtl" : undefined,
        );
        await expect(page.locator("html")).toHaveAttribute("dir", direction);
        await part.prepare?.(page);
        const element = part.element(page);
        await expect(element).toHaveCount(1);
        for (const language of ["en", "ar"] as const) {
          await setLanguage(page, language);
          await expect
            .poll(
              () => element.evaluate(part.facesRight),
              `${direction}, ${language}`,
            )
            .toBe(direction === "rtl");
        }
      }
    });

    test("keeps its parent's direction when nested", async ({
      page,
      origin,
    }) => {
      const story = stories.find(
        (entry) => entry.book === "ui" && entry.id === part.story,
      );
      expect(story, "built story exists").toBeDefined();
      if (!story) throw new Error(`Missing story: ${part.story}`);
      for (const direction of ["rtl", "ltr"] as const) {
        await openStory(
          page,
          origin,
          story,
          "light",
          [],
          direction === "rtl" ? "rtl" : undefined,
        );
        await setLanguage(page, direction === "rtl" ? "ar" : "en");
        await part.prepare?.(page);
        const element = part.element(page);
        await expect(element).toHaveCount(1);
        await element.evaluate(
          (node, dir) => {
            if (!node.parentElement) throw new Error("Missing part parent");
            node.parentElement.setAttribute("dir", dir);
          },
          direction === "rtl" ? "ltr" : "rtl",
        );
        await expect
          .poll(
            () => element.evaluate(part.facesRight),
            `nested in ${direction}`,
          )
          .toBe(direction === "ltr");
      }
    });
  });
}
