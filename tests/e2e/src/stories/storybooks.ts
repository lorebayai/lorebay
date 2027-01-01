import { expect, test as base, type Page } from "@playwright/test";
import { createReadStream, existsSync, readFileSync, statSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { extname, join, resolve, sep } from "node:path";

export type Story = {
  book: Book;
  id: string;
  title: string;
  name: string;
  phone: boolean;
  shortPhone: boolean;
  rightToLeft: boolean;
};
type Book = keyof typeof books;

export const repoRoot = resolve(import.meta.dirname, "../../../..");

export const computerFrame = { viewport: { width: 1280, height: 800 } };
export const phoneFrame = {
  viewport: { width: 375, height: 812 },
  hasTouch: true,
};

const books = {
  ui: join(repoRoot, "libs/ts/ui/storybook-static"),
  web: join(repoRoot, "libs/ts/web/storybook-static"),
};

const contentTypes: Record<string, string> = {
  ".css": "text/css",
  ".html": "text/html",
  ".jpg": "image/jpeg",
  ".js": "text/javascript",
  ".json": "application/json",
  ".mjs": "text/javascript",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".webm": "video/webm",
  ".webp": "image/webp",
  ".woff": "font/woff",
  ".woff2": "font/woff2",
};

export function listStories(): Story[] {
  return (Object.keys(books) as Book[]).flatMap((book) => {
    const index = join(books[book], "index.json");
    if (!existsSync(index)) {
      throw new Error(
        `${index} is missing; run moon run tests/e2e:story-sweep, which builds both Storybooks`,
      );
    }
    const { entries } = JSON.parse(readFileSync(index, "utf8")) as {
      entries: Record<
        string,
        {
          id: string;
          type: string;
          title: string;
          name: string;
          tags?: string[];
        }
      >;
    };
    return Object.values(entries)
      .filter((entry) => entry.type === "story")
      .map((entry) => ({
        book,
        id: entry.id,
        title: entry.title,
        name: entry.name,
        rightToLeft: (entry.tags ?? []).includes("rtl"),
        // A story renamed for its reviewers, such as "Worst case", keeps "phone" in its export's ID.
        phone:
          /\bphone\b/i.test(entry.name) ||
          /(?:^|-)phone(?:-|$)/.test(entry.id.split("--").at(-1) ?? ""),
        shortPhone: (entry.tags ?? []).includes("short-phone"),
      }));
  });
}

/** Serves each built Storybook under `/<book>/` on a loopback port. */
export async function serveStorybooks(
  roots: Record<string, string> = books,
): Promise<{
  origin: string;
  close: () => Promise<void>;
}> {
  const normalizedRoots = new Map(
    Object.entries(roots).map(([book, root]) => [book, resolve(root)]),
  );
  const server: Server = createServer((request, response) => {
    let path: string;
    try {
      path = decodeURIComponent(
        new URL(request.url ?? "/", "http://localhost").pathname,
      );
    } catch {
      response.writeHead(400).end();
      return;
    }
    const [, book, ...rest] = path.split("/");
    const bookRoot = book ? normalizedRoots.get(book) : undefined;
    const file = bookRoot && resolve(bookRoot, ...rest);
    if (
      !bookRoot ||
      !file ||
      !file.startsWith(bookRoot + sep) ||
      !existsSync(file) ||
      !statSync(file).isFile()
    ) {
      response.writeHead(404).end();
      return;
    }
    response.writeHead(200, {
      "content-type": contentTypes[extname(file)] ?? "application/octet-stream",
    });
    createReadStream(file).pipe(response);
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  const { port } = server.address() as AddressInfo;
  return {
    origin: `http://127.0.0.1:${String(port)}`,
    close: () =>
      new Promise<void>((done) => {
        server.close(() => {
          done();
        });
      }),
  };
}

export const test = base.extend<object, { origin: string }>({
  origin: [
    async ({}, use) => {
      const server = await serveStorybooks();
      await use(server.origin);
      await server.close();
    },
    { scope: "worker" },
  ],
});

export type Storybook = {
  __STORYBOOK_PREVIEW__?: {
    currentRender?: {
      phase?: string;
      story?: {
        storyGlobals: { viewport?: { value?: string }; direction?: string };
      };
    };
  };
};

export async function openStory(
  page: Page,
  origin: string,
  story: { book: string; id: string },
  theme: "light" | "dark",
  errors: string[],
  direction?: "rtl",
) {
  await page.emulateMedia({ colorScheme: theme, reducedMotion: "reduce" });
  const query = new URLSearchParams({
    id: story.id,
    viewMode: "story",
    globals: `theme:${theme};motion:reduce${direction ? ";direction:rtl" : ""}`,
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

export async function settle(page: Page) {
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
