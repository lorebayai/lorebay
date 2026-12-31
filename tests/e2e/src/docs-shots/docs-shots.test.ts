import { expect, test as base } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";

import {
  computerFrame,
  openStory,
  phoneFrame,
  repoRoot,
  serveStorybooks,
} from "../stories/storybooks";
import { docShots } from "./shots";

const defaultStorybook = "libs/ts/web/storybook-static";
const storybookDir = resolve(
  repoRoot,
  process.env.LOREBAY_DOCS_STORYBOOK?.trim() || defaultStorybook,
);
const imagesDir = join(repoRoot, "docs/images");

function loadStoryIds(root: string): Set<string> {
  const index = join(root, "index.json");
  if (!existsSync(index)) {
    throw new Error(
      `${index} is missing; run moon run tests/e2e:docs-shots or set LOREBAY_DOCS_STORYBOOK`,
    );
  }
  const { entries } = JSON.parse(readFileSync(index, "utf8")) as {
    entries: Record<string, { id: string; type: string }>;
  };
  return new Set(
    Object.values(entries)
      .filter((entry) => entry.type === "story")
      .map((entry) => entry.id),
  );
}

const test = base.extend<
  object,
  { docsServer: { origin: string; storyIds: Set<string> } }
>({
  docsServer: [
    async ({}, use) => {
      const storyIds = loadStoryIds(storybookDir);
      const server = await serveStorybooks({ docs: storybookDir });
      await use({ origin: server.origin, storyIds });
      await server.close();
    },
    { scope: "worker" },
  ],
});

for (const phone of [false, true]) {
  const group = docShots.filter((shot) => Boolean(shot.phone) === phone);
  if (!group.length) continue;
  test.describe(phone ? "phone shots" : "desktop shots", () => {
    test.use(phone ? phoneFrame : computerFrame);
    for (const shot of group) {
      test(`${shot.file} (${shot.story})`, async ({ page, docsServer }) => {
        expect(
          docsServer.storyIds.has(shot.story),
          `Missing story ${shot.story} in ${join(storybookDir, "index.json")}`,
        ).toBe(true);

        const errors: string[] = [];
        page.on("console", (message) => {
          if (message.type() === "error") errors.push(message.text());
        });
        page.on("pageerror", (error) => errors.push(error.message));

        await openStory(
          page,
          docsServer.origin,
          { book: "docs", id: shot.story },
          "light",
          errors,
        );
        expect(errors, "console and page errors").toEqual([]);

        mkdirSync(imagesDir, { recursive: true });
        await page.screenshot({
          path: join(imagesDir, shot.file),
          animations: "disabled",
          fullPage: false,
        });
      });
    }
  });
}
