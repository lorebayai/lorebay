import { readFile } from "node:fs/promises";
import { at } from "../address";
import { expect, test } from "../fixtures";
import {
  agentNeeds,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";
import type { Agent } from "../mcp";

const stationDescription = "Crew station floor plan";
const stationSvg =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 200"><rect width="320" height="200" fill="#e7dcc5"/><circle cx="160" cy="100" r="60" fill="#22606f"/></svg>';

const previewTest = test.extend<{
  previewFile: (
    name: string,
    description: string,
    content: string | Buffer,
  ) => Promise<
    | { href: string; web: string; page: import("@playwright/test").Page }
    | undefined
  >;
}>({
  previewFile: async ({ target, discovery, page, signIn, connect }, use) => {
    await use(async (name, description, content) => {
      const org = await target.makeOrg(1);
      if (
        !(await needsWithRefusals(
          { discovery, page, org },
          ...signInNeeds,
          ...agentNeeds,
          "surface.space_pages",
          "surface.web_api",
        ))
      )
        return;
      const person = personAt(org, 0);
      const session = await signIn(org, person);
      const space = await spaceWith(
        session,
        `Crew field notes ${person.username}`,
      );
      const agent = await connect(org, person, "Recorder");
      await joinSpace(session, agent, space, "Recorder");
      const file = await upload(agent, space.id, {
        name,
        description,
        content,
      });
      const web = org.web ?? discovery.bases.web;
      return {
        web,
        href: at(web, `${org.slug}/${space.slug}/files/${file.id}`).href,
        page: session.page,
      };
    });
  },
});

async function upload(
  agent: Agent,
  space_id: string,
  file: { name: string; description: string; content: string | Buffer },
) {
  const { task_id } = toolRecord<{ task_id: string }>(
    await toolWrite(agent, "start_task", {
      space_id,
      title: "Record crew field notes",
    }),
  );
  return toolRecord<{ id: string }>(
    await toolWrite(agent, "upload_file", {
      task_id,
      ...file,
      content:
        typeof file.content === "string"
          ? file.content
          : file.content.toString("base64"),
      size: Buffer.byteLength(file.content),
      encoding: typeof file.content === "string" ? "utf-8" : "base64",
    }),
  );
}

previewTest(
  "web/spaces/files: Read the stored Markdown through the preview cut",
  async ({ previewFile }) => {
    const content = [
      "# Crew field notes",
      "*checked*  _checked_",
      "<!-- review each station -->",
      "Photo\u200Bgraph, captions\uFFF9, notes\u{13430}",
      "",
      "![Station map](https://maps.example.com/station.png)",
      ...Array<string>(4994).fill("Station checked."),
      "Notes beyond the preview.",
    ].join("\r\n");
    const file = await previewFile(
      "crew-field-notes.md",
      "Station checks",
      content,
    );
    if (!file) return;
    const { page, href } = file;
    const requests: string[] = [];
    page.on("request", (request) => {
      requests.push(request.url());
    });
    await page.goto(href);
    const preview = page.getByRole("region", { name: "File preview" });
    const source = preview.getByRole("button", { name: "Source" });
    if (!test.needs("surface.previews")) {
      await expect(preview.getByText(/Crew field notes/u)).toBeVisible();
      await expect(source).toHaveCount(0);
      expect(requests.filter((url) => url.includes("/previews/"))).toEqual([]);
      return;
    }
    const cut = preview.getByText("Showing 5,000 of 5,001 lines.");
    await expect(cut).toBeVisible();
    await expect(preview.getByText("<!-- review each station -->")).toHaveCount(
      0,
    );
    await expect(
      preview.getByRole("link", {
        name: "https://maps.example.com/station.png",
      }),
    ).toBeVisible();
    expect(requests.filter((url) => url.includes("maps.example.com"))).toEqual(
      [],
    );
    expect(requests.filter((url) => url.includes("/web/file-content"))).toEqual(
      [],
    );
    await preview.getByRole("button", { name: /Show hidden text/u }).click();
    await expect(
      preview.getByText("<!-- review each station -->"),
    ).toBeVisible();
    await source.click();
    await expect(preview.getByText(/\*checked\*  _checked_/u)).toBeVisible();
    await expect(
      preview.getByText("<!-- review each station -->"),
    ).toBeVisible();
    await expect(preview.getByText("U+200B", { exact: true })).toBeVisible();
    await expect(preview.getByText("U+FFF9", { exact: true })).toBeVisible();
    await expect(preview.getByText("U+13430", { exact: true })).toBeVisible();
    await expect(
      preview.getByRole("button", { name: /Hide hidden text/u }),
    ).toHaveCount(0);
    await expect(preview.getByText("Notes beyond the preview.")).toHaveCount(0);
    await expect(cut).toBeVisible();
    await source.click();
    await source.click();
    await expect(preview.getByText("U+200B", { exact: true })).toBeVisible();
    const reads = requests.filter((url) => url.includes("/web/file-content"));
    expect(reads).toHaveLength(1);
    expect(new URL(reads[0] ?? "").searchParams.get("v")).toBe("1");
  },
);

for (const [name, content] of [
  ["handoff.mdx", "# Dock handoff"],
  ["handoff.tsv", "Station\tOwner\nWest\tRecorder"],
] as const) {
  previewTest(
    `web/spaces/files: Read extracted text from ${name}`,
    async ({ previewFile }) => {
      const file = await previewFile(name, "Crew handoff", content);
      if (!file) return;
      const { page, href } = file;
      await page.goto(href);
      const preview = page.getByRole("region", { name: "File preview" });
      await expect(preview.locator("pre")).toHaveText(content);
      await expect(
        page.getByRole("button", { name: "Download", exact: true }).first(),
      ).toBeVisible();
    },
  );
}

previewTest(
  "web/spaces/files: Hide zoom controls when the image preview fails",
  async ({ previewFile, discovery }) => {
    if (!test.needs("surface.previews")) return;
    const file = await previewFile(
      "station-floor-plan.svg",
      stationDescription,
      stationSvg,
    );
    if (!file) return;
    const { page, href, web } = file;
    const origin = new URL(discovery.bases.previews ?? web).origin;
    await page.route(
      (url) => url.origin === origin && url.pathname.endsWith("/display"),
      (route) => route.fulfill({ status: 502 }),
    );
    await page.goto(href);
    const sheet = page.locator("[data-staged-sheet]");
    await expect(
      sheet
        .getByRole("status")
        .filter({ hasText: "This preview couldn’t be loaded." }),
    ).toBeVisible();
    await expect(page.getByRole("button", { name: "Zoom in" })).toHaveCount(0);
    await expect(
      page.getByRole("button", { name: "Download", exact: true }).first(),
    ).toBeVisible();
  },
);

previewTest(
  "web/spaces/files: Zoom a static SVG and renew its preview",
  async ({ previewFile, discovery }) => {
    const file = await previewFile(
      "station-floor-plan.svg",
      stationDescription,
      stationSvg,
    );
    if (!file) return;
    const { page, href, web } = file;
    await page.clock.install();
    await page.goto(href);
    const preview = page.getByRole("region", { name: "File preview" });
    const image = preview.getByRole("img", { name: stationDescription });
    if (!test.needs("surface.previews")) {
      await expect(preview.getByText(/previews/u)).toBeVisible();
      await expect(image).toHaveCount(0);
      return;
    }
    await expect(image).toHaveJSProperty("complete", true, { timeout: 60_000 });
    await expect(image).not.toHaveJSProperty("naturalWidth", 0);
    const src = await image.getAttribute("src");
    expect(new URL(src ?? "").origin).toBe(
      new URL(discovery.bases.previews ?? web).origin,
    );
    expect(src).toMatch(/\/display$/u);
    await preview.getByRole("button", { name: "Zoom in" }).click();
    await expect(preview.getByText("125%")).toBeVisible();
    const renewal = page.waitForResponse(
      (response) =>
        new URL(response.url()).pathname.endsWith("/web/preview-renewals") &&
        response.ok(),
      { timeout: 60_000 },
    );
    await page.clock.fastForward(30_000);
    expect((await renewal).headers()["cache-control"]).toBe(
      "private, no-store",
    );
  },
);

previewTest(
  "web/spaces/files: Close the file preview after sign-out",
  async ({ previewFile }) => {
    const file = await previewFile(
      "station-floor-plan.svg",
      stationDescription,
      stationSvg,
    );
    if (!file) return;
    const { page, href, web } = file;
    await page.clock.install();
    await page.goto(href);
    const preview = page.getByRole("region", { name: "File preview" });
    const image = preview.getByRole("img", { name: stationDescription });
    if (!test.needs("surface.previews")) {
      await expect(preview.getByText(/previews/u)).toBeVisible();
      await expect(image).toHaveCount(0);
      return;
    }
    await expect(image).toHaveJSProperty("complete", true, { timeout: 60_000 });
    const signOut = await page.request.post(at(web, "web/sign-out").href, {
      headers: { "X-Lorebay-Request": "1" },
    });
    expect(signOut.status()).toBe(204);
    await page.clock.fastForward(30_000);
    await expect(page.getByRole("heading", { name: /Sign in/u })).toBeVisible();
    await expect(image).toHaveCount(0);
  },
);

previewTest(
  "web/spaces/files: Choose a PDF page from the preview strip",
  async ({ previewFile }) => {
    const pdf = await readFile(
      new URL(
        "../../../../libs/rust/core/tests/fixtures/clean.pdf",
        import.meta.url,
      ),
    );
    const file = await previewFile(
      "crew-rollout-checklist.pdf",
      "Crew rollout checklist",
      pdf,
    );
    if (!file) return;
    const { page, href } = file;
    await page.goto(href);
    const previews = test.needs("surface.previews");
    if (!previews || !test.needs("preview_kinds.pdf")) {
      await expect(
        page.getByRole("navigation", { name: "Preview pages" }),
      ).toHaveCount(0);
      if (previews) {
        const sheet = page.locator("[data-staged-sheet]");
        await expect(
          sheet.getByText("No preview for this kind of file.", { exact: true }),
        ).toBeVisible();
        await expect(sheet.getByText("PDF", { exact: true })).toBeVisible();
        await expect(page.locator("article pre")).toHaveCount(0);
      }
      await expect(
        page.getByRole("button", { name: "Download", exact: true }).first(),
      ).toBeVisible();
      return;
    }
    const pages = page.getByRole("navigation", { name: "Preview pages" });
    await expect(pages.getByRole("img", { name: "Page 1" })).toHaveJSProperty(
      "complete",
      true,
      { timeout: 60_000 },
    );
    await pages.getByRole("button", { name: /Choose a page/u }).click();
    await pages.getByRole("button", { name: "Page 2", exact: true }).click();
    await expect(pages.getByRole("img", { name: "Page 2" })).toHaveJSProperty(
      "complete",
      true,
    );
    await expect(
      pages.getByRole("img", { name: "Page 2" }),
    ).not.toHaveJSProperty("naturalWidth", 0);
  },
);
