import { expect, type Page } from "@playwright/test";

/** Expects the link notice a signed-in person gets at an address whose page this server's web doesn't show. */
export async function expectLinkNotice(page: Page): Promise<void> {
  // With no object the title says it; otherwise the line under the header.
  await expect(
    page.getByText(
      /^(?:This isn’t on the web yet\.|This page isn’t on the web yet)$/u,
    ),
  ).toBeVisible();
}

/** Expects the generic page, which never says whether an address exists or the reader can't open it. */
export async function expectGenericPage(page: Page): Promise<void> {
  await expect(
    page.getByRole("heading", {
      level: 1,
      name: "This doesn’t exist or you don’t have access",
      exact: true,
    }),
  ).toBeVisible();
}
