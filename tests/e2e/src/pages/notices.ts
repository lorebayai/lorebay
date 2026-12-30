import { expect, type Locator, type Page } from "@playwright/test";

/** The link notice a signed-in person gets at an address whose page this server's web doesn't show. */
export function linkNotice(page: Page): Locator {
  // A title that is the sentence stands alone, and the breadcrumb repeats it; else a line says it.
  return page
    .getByRole("heading", {
      level: 1,
      name: "This page isn’t on the web yet",
      exact: true,
    })
    .or(page.getByText(/^This (?:page )?isn’t on the web yet\.$/u))
    .or(page.getByText(/Copy the prompt and paste it in its chat\.$/u));
}

export async function expectLinkNotice(page: Page): Promise<void> {
  await expect(linkNotice(page)).toBeVisible();
}

/** Expects the generic page, which never says whether an address exists or the reader can't open it. */
export async function expectGenericPage(page: Page): Promise<void> {
  await expect(
    page.getByRole("heading", {
      level: 1,
      name: "We can't open this page",
      exact: true,
    }),
  ).toBeVisible();
  await expect(
    page.getByText(
      "The link may be old, or you may not have access. Ask the person who sent it.",
      { exact: true },
    ),
  ).toBeVisible();
}
