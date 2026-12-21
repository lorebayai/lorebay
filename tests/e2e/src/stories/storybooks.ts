import { createReadStream, existsSync, readFileSync, statSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { extname, join, resolve, sep } from "node:path";

export type Story = {
  book: Book;
  id: string;
  phone: boolean;
  rightToLeft: boolean;
};
type Book = keyof typeof books;

const repoRoot = resolve(import.meta.dirname, "../../../..");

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
        { id: string; type: string; name: string; tags?: string[] }
      >;
    };
    return Object.values(entries)
      .filter((entry) => entry.type === "story")
      .map((entry) => ({
        book,
        id: entry.id,
        rightToLeft: (entry.tags ?? []).includes("rtl"),
        // A story renamed for its reviewers, such as "Worst case", keeps "phone" in its export's ID.
        phone:
          /\bphone\b/i.test(entry.name) ||
          /(?:^|-)phone(?:-|$)/.test(entry.id.split("--").at(-1) ?? ""),
      }));
  });
}

/** Serves each built Storybook under `/<book>/` on a loopback port. */
export async function serveStorybooks(): Promise<{
  origin: string;
  close: () => Promise<void>;
}> {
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
    const bookRoot =
      book && Object.hasOwn(books, book) ? books[book as Book] : undefined;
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
