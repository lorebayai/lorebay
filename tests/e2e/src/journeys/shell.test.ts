import { expect, test } from "../fixtures";
import {
  browserSignInNeeds,
  needsWithRefusals,
  openInbox,
  personAt,
} from "../flows";
import { Shell } from "../pages/shell";

test("web/shell/navigation: Reach my account, Help and shortcuts and Sign out from the avatar menu", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  if (
    !(await needsWithRefusals({ discovery, page, org }, ...browserSignInNeeds))
  ) {
    return;
  }
  const web = discovery.bases.web;
  const { page: signedIn } = await signIn(org, personAt(org, 0));
  const shell = new Shell(signedIn, web);
  await openInbox(signedIn, web, org.slug, org.name);

  await test.step("the avatar menu holds my account's pages, Help and shortcuts, and Sign out", async () => {
    const menu = await shell.openAccountMenu();
    const profile = test.needs("surface.profile");
    for (const item of ["Profile", "Settings"]) {
      const entry = menu.getByRole("menuitem", { name: item, exact: true });
      if (profile) await expect(entry).toBeVisible();
      else await expect(entry).toHaveCount(0);
    }
    await expect(shell.helpItem(menu)).toBeVisible();
    await expect(
      menu.getByRole("menuitem", { name: "Sign out", exact: true }),
    ).toBeVisible();
    await signedIn.keyboard.press("Escape");
    await expect(menu).toBeHidden();
  });

  if (!test.needs("surface.single_key_shortcuts")) {
    await test.step("Help and shortcuts offers no single-key switch", async () => {
      const shortcuts = await shell.openShortcuts();
      await expect(shell.singleKeys(shortcuts)).toHaveCount(0);
      await signedIn.keyboard.press("Escape");
      await expect(shortcuts).toBeHidden();
    });
    return;
  }

  await test.step("with single-key shortcuts on, the Help item shows ? and ? opens it", async () => {
    const shortcuts = await shell.openShortcuts();
    await shell.setSingleKeys(shortcuts, true);
    await signedIn.keyboard.press("Escape");
    await expect(shortcuts).toBeHidden();
    const menu = await shell.openAccountMenu();
    await expect(
      shell.helpItem(menu).getByText("Question mark", { exact: true }),
    ).toHaveCount(1);
    await signedIn.keyboard.press("Escape");
    await signedIn.keyboard.press("?");
    await expect(shortcuts).toBeVisible();
  });

  await test.step("with them off, the Help item drops ? and ? opens nothing", async () => {
    const shortcuts = shell.shortcuts();
    await shell.setSingleKeys(shortcuts, false);
    await signedIn.keyboard.press("Escape");
    await expect(shortcuts).toBeHidden();
    await signedIn.keyboard.press("?");
    const menu = await shell.openAccountMenu();
    await expect(
      shell.helpItem(menu).getByText("Question mark", { exact: true }),
    ).toHaveCount(0);
    await signedIn.keyboard.press("Escape");
    await expect(shortcuts).toBeHidden();
  });
});
