import { readFile } from "node:fs/promises";
import { join } from "node:path";

import { at } from "../address";
import { expect, test } from "../fixtures";
import type { Pool } from "../lorebayd/target";
import { Shell } from "../pages/shell";

test("core/deploy/setup: Setup link sets password and lands signed in as Server admin", async ({
  discovery,
  page,
}) => {
  const setupLink = process.env.SETUP_LINK;
  if (!setupLink) throw new Error("SETUP_LINK is required");
  const folder = process.env.LOREBAY_E2E_FOLDER;
  if (!folder) throw new Error("LOREBAY_E2E_FOLDER is required");
  const pool = JSON.parse(
    await readFile(join(folder, "pool.json"), "utf8"),
  ) as Pool;

  await page.goto(setupLink);
  await page.getByLabel("New password", { exact: true }).fill(pool.password);
  await page
    .getByRole("button", { name: "Save password", exact: true })
    .click();
  await page.waitForURL((url) => url.pathname !== new URL(setupLink).pathname);

  const shell = new Shell(page, discovery.bases.web);
  await shell.expectLoaded();
  await page.goto(at(discovery.bases.web, "team/settings/members").href);
  await expect(
    page
      .getByRole("list", { name: "Members", exact: true })
      .locator('[data-member="server-admin"]'),
  ).toContainText("Admin");
});
