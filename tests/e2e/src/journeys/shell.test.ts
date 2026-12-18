import type { Page } from "@playwright/test";

import { expectGenericPage, expectLinkNotice } from "../pages/notices";
import { cliSignInNeeds, readNamespacePermissions } from "../flows";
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
  const session = await signIn(org, personAt(org, 0));
  const signedIn = session.page;
  const shell = new Shell(signedIn, web);
  await openInbox(signedIn, web, org.slug, org.name);

  await test.step("the avatar menu holds my account's pages, Help and shortcuts, and Sign out", async () => {
    const menu = await shell.openAccountMenu();
    const profile = test.needs("surface.profile");
    for (const item of ["Profile", "Settings"]) {
      const entry = shell.menuItem(menu, item);
      if (profile) await expect(entry).toBeVisible();
      else await expect(entry).toHaveCount(0);
    }
    await expect(shell.helpItem(menu)).toBeVisible();
    await expect(shell.menuItem(menu, "Sign out")).toBeVisible();
    await signedIn.keyboard.press("Escape");
    await expect(menu).toBeHidden();
  });

  await test.step("Settings addresses keep one shell and their served view, notice or refusal", async () => {
    let permissions: ReadonlySet<string> | undefined;
    let checkedPermissionNeeds = false;
    let canReadPermissions = false;
    const rows = [
      ["/settings", "profile", undefined, "Profile"],
      ["/settings/profile", "profile", undefined, "Profile"],
      [
        "/settings/security",
        "sign_in_security",
        undefined,
        "Sign-in & security",
      ],
      ["/settings/notifications", "notifications", undefined, "Notifications"],
      ["/settings/appearance", "appearance"],
      ["/settings/tokens", "tokens"],
      ["/settings/webhooks", "webhooks"],
      ["/settings/export", "profile"],
      [`/${org.slug}/settings`, "namespace_settings", "read_tenant"],
      [`/${org.slug}/settings/members`, "members", "read_tenant"],
      [
        `/${org.slug}/settings/members/${personAt(org, 0).username}`,
        "members",
        "read_tenant",
      ],
      [`/${org.slug}/settings/audit-log`, "audit_log", "read_audit_log"],
      [`/${org.slug}/settings/agents`, "agent_registry", "manage_agents"],
    ] as const;
    for (const [path, surface, permission, servedHeading] of rows) {
      if (permission && discovery.surfaces.includes(surface)) {
        if (!checkedPermissionNeeds) {
          canReadPermissions = await needsWithRefusals(
            { discovery, page, org },
            "surface.web_api",
            ...cliSignInNeeds,
          );
          checkedPermissionNeeds = true;
          if (canReadPermissions)
            permissions = await readNamespacePermissions(
              discovery,
              session,
              org.slug,
            );
        }
        if (!canReadPermissions) continue;
      }
      const address = discovery.bases.web + path;
      await signedIn.goto(address);
      await expect(signedIn).toHaveURL(address);
      await expect(signedIn.getByRole("main")).toHaveCount(1);
      if (
        discovery.surfaces.includes(surface) &&
        permission &&
        !permissions?.has(permission)
      )
        await expectGenericPage(signedIn);
      else if (servedHeading && discovery.surfaces.includes(surface)) {
        await expect(
          signedIn.getByRole("heading", {
            name: servedHeading,
            exact: true,
            level: 1,
          }),
        ).toBeVisible();
        if (path === "/settings/notifications")
          await expectNotificationsSettings(
            signedIn,
            discovery.capabilities.notifier_channels.includes("email"),
          );
      } else await expectLinkNotice(signedIn);
    }
    await openInbox(signedIn, web, org.slug, org.name);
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
    await shell.expectHelpShortcut(menu, true);
    await signedIn.keyboard.press("Escape");
    await expect(menu).toBeHidden();
    await signedIn.keyboard.press("?");
    await expect(shortcuts).toBeVisible();
  });

  await test.step("with them off, the Help item drops ? and ? opens nothing", async () => {
    const shortcuts = shell.shortcuts();
    await shell.setSingleKeys(shortcuts, false);
    await signedIn.keyboard.press("Escape");
    await expect(shortcuts).toBeHidden();
    const menu = await shell.openAccountMenu();
    await shell.expectHelpShortcut(menu, false);
    await signedIn.keyboard.press("Escape");
    await expect(menu).toBeHidden();
    await signedIn.keyboard.press("?");
    await expect(shortcuts).toBeHidden();
  });
});

async function expectNotificationsSettings(page: Page, hasEmail: boolean) {
  if (!hasEmail) {
    const notice = page.getByText("This Lorebay server doesn't support email.");
    await expect(notice).toBeVisible();
    await expect(page.getByRole("switch")).toHaveCount(0);
    await page.reload();
    await expect(notice).toBeVisible();
    return;
  }
  const requestToggle = page.getByRole("switch", {
    name: "Email me at once when something waits on me",
  });
  const wasChecked = await requestToggle.isChecked();
  const toggleAndWait = async () => {
    const save = page.waitForResponse(
      (res) =>
        res.request().method() === "POST" &&
        res.url().includes("/settings/notifications"),
    );
    await requestToggle.click();
    await save;
  };
  await toggleAndWait();
  await page.reload();
  await expect(requestToggle).toBeChecked({ checked: !wasChecked });
  await toggleAndWait();
  await expect(requestToggle).toBeChecked({ checked: wasChecked });
}
