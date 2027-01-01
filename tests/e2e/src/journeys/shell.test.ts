import { discoverySchema, listPeople } from "@lorebay/web/api";
import { randomUUID } from "node:crypto";
import { readFile } from "node:fs/promises";

import type { Page } from "@playwright/test";

import { expectGenericPage, expectLinkNotice } from "../pages/notices";
import { at, sameAddress } from "../address";
import {
  addDatabasePerson,
  agentNeeds,
  asPerson,
  browserSignInNeeds,
  cliSignInNeeds,
  httpRefusal,
  joinSpace,
  needsWithRefusals,
  openInbox,
  personAt,
  readNamespacePermissions,
  signInNeeds,
  spaceWith,
} from "../flows";
import { newIdempotencyKey } from "../idempotency";
import { expect, test } from "../fixtures";
import { Shell } from "../pages/shell";

function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/gu, "\\$&");
}

test("web/shell/navigation: Reach my account, Help and shortcuts and Sign out from the avatar menu", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(2);
  if (
    !(await needsWithRefusals({ discovery, page, org }, ...browserSignInNeeds))
  ) {
    return;
  }
  const web = discovery.bases.web;
  const owner = personAt(org, 0);
  const other = personAt(org, 1);
  const session = await signIn(org, owner);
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

  let permissions: ReadonlySet<string> | undefined;
  let checkedPermissionNeeds = false;
  let canReadPermissions = false;
  const ensurePermissions = async () => {
    if (!checkedPermissionNeeds) {
      canReadPermissions = await needsWithRefusals(
        { discovery, page, org },
        "surface.web_api",
        ...cliSignInNeeds,
      );
      checkedPermissionNeeds = true;
      if (canReadPermissions) {
        permissions = await readNamespacePermissions(
          discovery,
          session,
          org.slug,
        );
      }
    }
    return canReadPermissions;
  };

  if (
    discovery.surfaces.includes("namespace_page") ||
    (discovery.surfaces.includes("namespace_settings") &&
      discovery.surfaces.includes("members"))
  ) {
    await ensurePermissions();
  }

  await test.step("Settings addresses keep one shell and their served view, notice or refusal", async () => {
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
      ["/settings/appearance", "appearance", undefined, "Appearance"],
      ["/settings/export", "profile", undefined, "Export"],
      [
        `/${org.slug}/settings/audit-log`,
        "audit_log",
        "read_audit_log",
        "Audit log",
      ],
      [
        `/${org.slug}/settings/agents`,
        "agent_registry",
        "manage_agents",
        "Members",
      ],
    ] as const;
    // A personal address is completed with the namespace this browser drew last.
    const completed = (address: string) => `${address}?namespace=${org.slug}`;
    for (const [path, surface, permission, servedHeading] of rows) {
      const released = discovery.surfaces.includes(surface);
      const languageOffered =
        surface === "appearance" && target.facts.offersLanguageChoice;
      if (permission && released) {
        if (!(await ensurePermissions())) continue;
      }
      const address = discovery.bases.web + path;
      await signedIn.goto(address);
      await expect(signedIn).toHaveURL(
        path.startsWith("/settings") ? completed(address) : address,
      );
      await expect(signedIn.getByRole("main")).toHaveCount(1);
      if (released && permission && !permissions?.has(permission))
        await expectGenericPage(signedIn);
      else if (released || languageOffered) {
        await expect(
          signedIn.getByRole("heading", {
            name: servedHeading,
            exact: true,
            level: 1,
          }),
        ).toBeVisible();
        if (path === "/settings/export")
          await expect(
            signedIn.getByRole("button", { name: "Start" }),
          ).toBeVisible();
        if (path === "/settings/notifications")
          await expectNotificationsSettings(
            signedIn,
            discovery.capabilities.notifier_channels.includes("email"),
          );
        if (languageOffered)
          await expect(
            signedIn.getByRole("combobox", { name: "Language", exact: true }),
          ).toBeVisible();
        if (surface === "appearance" && released)
          await expectAppearanceSettings(
            signedIn,
            async () => {
              const second = await signIn(org, owner);
              const liveOpen = test.needs("surface.live")
                ? second.page.waitForResponse("**/web/live?*")
                : undefined;
              await openInbox(second.page, web, org.slug, org.name);
              await liveOpen;
              return second.page;
            },
            test.needs("surface.live"),
          );
      } else await expectLinkNotice(signedIn);
    }
    // These pages aren't built, so their addresses go to Settings where it is served.
    for (const section of ["tokens", "webhooks"]) {
      const address = `${discovery.bases.web}/settings/${section}`;
      const settings = `${discovery.bases.web}/settings`;
      await signedIn.goto(address);
      if (discovery.surfaces.includes("profile"))
        await expect(signedIn).toHaveURL(completed(settings));
      else {
        await expect(signedIn).toHaveURL(completed(address));
        await expectLinkNotice(signedIn);
      }
    }
    await openInbox(signedIn, web, org.slug, org.name);
  });

  if (test.needs("surface.namespace_page")) {
    await test.step("an org's page opens its spaces and creates a space", async () => {
      const orgUrl = at(web, org.slug);
      await signedIn.goto(orgUrl.href);
      await signedIn.waitForURL((url) => sameAddress(url, orgUrl));
      await shell.expectNamespace(org.name);
      if (canReadPermissions && !permissions?.has("write_content")) return;
      const spaceName = `Shell space ${randomUUID().slice(0, 6)}`;
      await signedIn
        .getByRole("button", { name: "Create a space", exact: true })
        .click();
      await signedIn.getByLabel("Name", { exact: true }).fill(spaceName);
      await signedIn
        .getByRole("button", { name: "Create space", exact: true })
        .click();
      await signedIn.waitForURL(
        (url) =>
          url.pathname.startsWith(`/${encodeURIComponent(org.slug)}/`) &&
          url.pathname !== `/${encodeURIComponent(org.slug)}/`,
      );
      await expect(signedIn.getByRole("main")).toHaveCount(1);
      await signedIn.goto(orgUrl.href);
      await expect(
        signedIn.getByRole("link", {
          name: new RegExp(escapeRegExp(spaceName)),
        }),
      ).toBeVisible();
    });
  }

  let nonAdminSession: Awaited<ReturnType<typeof signIn>> | undefined;
  if (
    test.needs("surface.namespace_settings") &&
    test.needs("surface.members")
  ) {
    await test.step("org settings open Members, and a non-admin member sees no admin controls", async () => {
      const nsMenu = await shell.openNamespaceMenu(org.name);
      await shell.menuItem(nsMenu, `\u2068${org.name}\u2069 settings`).click();
      const membersUrl = at(web, `${org.slug}/settings/members`);
      await signedIn.waitForURL(membersUrl.href);
      await expect(
        signedIn.getByRole("heading", {
          level: 1,
          name: "Members",
          exact: true,
        }),
      ).toBeVisible();

      const findPerson = async (
        caller: typeof session,
        username: string,
      ): Promise<{ id: string; name: string } | undefined> => {
        if (!canReadPermissions) return;
        let cursor: string | undefined;
        for (;;) {
          const query = cursor
            ? `limit=100&cursor=${encodeURIComponent(cursor)}`
            : "limit=100";
          const response = await asPerson(
            discovery,
            caller,
            `v1/namespaces/${encodeURIComponent(org.slug)}/people?${query}`,
          );
          expect(response.status).toBe(200);
          const body = (await response.json()) as {
            items: { id: string; username: string; name: string }[];
            next_cursor?: string | null;
          };
          const match = body.items.find(
            (person) => person.username === username,
          );
          if (match) return match;
          if (!body.next_cursor) return undefined;
          cursor = body.next_cursor;
        }
      };

      const otherPerson = await findPerson(session, other.username);
      const otherLabel = otherPerson?.name ?? other.username;
      const memberUrl = at(
        web,
        `${org.slug}/settings/members/${encodeURIComponent(other.username)}`,
      );
      if (otherPerson) {
        membersUrl.searchParams.set("q", otherPerson.name);
        await signedIn.goto(membersUrl.href);
        await signedIn
          .getByRole("list", { name: "Members", exact: true })
          .getByRole("link")
          .and(signedIn.locator(`[data-member="${other.username}"]`))
          .click();
      } else {
        await signedIn.goto(memberUrl.href);
      }
      await expect(signedIn).toHaveURL(
        (url) => url.pathname === memberUrl.pathname,
      );
      await expect(
        signedIn.getByRole("heading", {
          name: new RegExp(escapeRegExp(otherLabel)),
        }),
      ).toBeVisible();

      let nonAdmin = session;
      let targetUser = other;
      let targetRecord = otherPerson;
      if (permissions?.has("manage_members")) {
        await signedIn.getByRole("button", { name: /^Role for /i }).click();
        await signedIn.getByRole("menuitemradio", { name: /^Admin\b/ }).click();
        await expect(signedIn.getByText("Saved")).toBeVisible();
        await signedIn.getByRole("button", { name: /^Role for /i }).click();
        await signedIn
          .getByRole("menuitemradio", { name: /^Member\b/ })
          .click();
        await expect(signedIn.getByText("Saved")).toBeVisible();

        nonAdmin = await signIn(org, other);
        nonAdminSession = nonAdmin;
        targetUser = owner;
        targetRecord = await findPerson(nonAdmin, owner.username);
        await nonAdmin.page.goto(
          at(web, `${org.slug}/settings/members/${owner.username}`).href,
        );
      }

      const memberPage = nonAdmin.page;
      await expect(
        memberPage.getByRole("button", { name: /^Role for /i }),
      ).toHaveCount(0);
      await expect(
        memberPage.getByRole("button", { name: "Remove…" }),
      ).toHaveCount(0);

      if (targetRecord) {
        const roleWrite = await asPerson(
          discovery,
          nonAdmin,
          `v1/namespaces/${encodeURIComponent(org.slug)}/people/${encodeURIComponent(targetRecord.id)}`,
          {
            method: "PATCH",
            headers: {
              "content-type": "application/json",
              "idempotency-key": newIdempotencyKey(),
            },
            body: JSON.stringify({ role: "admin" }),
          },
        );
        httpRefusal(roleWrite.status);
      }

      await memberPage.goto(at(web, `${targetUser.username}/settings`).href);
      await expectGenericPage(memberPage);

      await openInbox(signedIn, web, org.slug, org.name);
    });
  }

  if (
    test.needs("surface.namespace_settings") &&
    test.needs("surface.audit_log")
  ) {
    await test.step("org settings open Audit log for admins and hide it from a non-admin member", async () => {
      const canReadAuditLog = !permissions || permissions.has("read_audit_log");
      if (canReadAuditLog) {
        await signedIn.goto(at(web, `${org.slug}/settings`).href);
        await shell.settingsItem("Audit log").click();
        await signedIn.waitForURL(
          at(web, `${org.slug}/settings/audit-log`).href,
        );
        await expect(
          signedIn.getByRole("heading", {
            level: 1,
            name: "Audit log",
            exact: true,
          }),
        ).toBeVisible();

        const auditLog = signedIn.getByRole("region", {
          name: "Audit log",
          exact: true,
        });
        const auditEvents = auditLog.getByRole("list", {
          name: "Audit events",
          exact: true,
        });
        const privateEvents = auditLog.getByText(
          /^\d+ events? in \d+ private spaces?$/,
        );
        // The Settings loading view also shows the heading and Actor control.
        await expect(
          auditEvents
            .or(
              auditLog.getByRole("heading", {
                name: "Nothing happened yet.",
                exact: true,
              }),
            )
            .or(privateEvents)
            .first(),
        ).toBeVisible();

        await signedIn.getByRole("button", { name: /^Filter\b/ }).click();
        await signedIn.getByRole("combobox", { name: /^Actor, / }).click();
        await signedIn
          .getByRole("option", { name: "People", exact: true })
          .click();
        await signedIn.waitForURL(
          (url) => url.searchParams.get("actor") === "people",
        );
        await signedIn.getByRole("combobox", { name: /^Actor, / }).click();
        await signedIn
          .getByRole("option", { name: "People and agents", exact: true })
          .click();
        await signedIn.waitForURL((url) => !url.searchParams.has("actor"));
        await signedIn.keyboard.press("Escape");

        const downloadPromise = signedIn.waitForEvent("download");
        await signedIn
          .getByRole("button", { name: "Export", exact: true })
          .click();
        const download = await downloadPromise;
        expect(download.suggestedFilename()).toBe("audit-log.csv");
        const csvPath = await download.path();
        expect(csvPath).toBeTruthy();
        const csv = await readFile(csvPath, "utf8");
        expect(csv.startsWith("event_id,occurred_at,kind,")).toBe(true);
        const exportEntry = auditEvents
          .getByText(/exported the audit log/)
          .first();
        await expect(exportEntry).toBeVisible();

        if (canReadPermissions && nonAdminSession) {
          const created = await asPerson(
            discovery,
            nonAdminSession,
            `v1/namespaces/${encodeURIComponent(org.slug)}/spaces`,
            {
              method: "POST",
              headers: {
                "content-type": "application/json",
                "idempotency-key": newIdempotencyKey(),
              },
              body: JSON.stringify({
                name: `Audit ${randomUUID()}`,
                visibility: "private",
              }),
            },
          );
          await created.body?.cancel();
          expect(created.status).toBe(201);
          await expect(async () => {
            await signedIn.reload();
            await expect(privateEvents).toBeVisible({ timeout: 1000 });
          }).toPass();
        }

        await shell.usePhone();
        try {
          await expect(exportEntry).toBeVisible();
          await shell.openSettingsIndex();
          await expect(
            signedIn.getByRole("navigation", {
              name: `\u2068${org.name}\u2069 settings`,
              exact: true,
            }),
          ).toBeVisible();
        } finally {
          await signedIn.setViewportSize({ width: 1280, height: 720 });
        }
      }

      if (
        !canReadAuditLog ||
        (canReadPermissions && permissions?.has("manage_members"))
      ) {
        const memberSession = canReadAuditLog
          ? (nonAdminSession ?? (await signIn(org, other)))
          : session;
        const memberPage = memberSession.page;
        const memberShell = new Shell(memberPage, web);
        await memberPage.goto(at(web, `${org.slug}/settings`).href);
        await expect(memberShell.settingsItem("Members")).toBeVisible();
        await expect(memberShell.settingsItem("Audit log")).toHaveCount(0);
        await memberPage.goto(at(web, `${org.slug}/settings/audit-log`).href);
        await expectGenericPage(memberPage);
        if (canReadPermissions) {
          const refused = await asPerson(
            discovery,
            memberSession,
            `v1/namespaces/${encodeURIComponent(org.slug)}/audit-events`,
          );
          await refused.body?.cancel();
          httpRefusal(refused.status);
        }
      }

      if (canReadAuditLog) {
        await openInbox(signedIn, web, org.slug, org.name);
      }
    });
  }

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

  await test.step("with them off, the Help item drops ?, reload and a second session keep them off, and turning them back on restores ?", async () => {
    const shortcuts = shell.shortcuts();
    await shell.setSingleKeys(shortcuts, false);
    await signedIn.keyboard.press("Escape");
    await expect(shortcuts).toBeHidden();
    await signedIn.reload();
    const menu = await shell.openAccountMenu();
    await shell.expectHelpShortcut(menu, false);
    await signedIn.keyboard.press("Escape");
    await expect(menu).toBeHidden();
    await signedIn.keyboard.press("?");
    await expect(shortcuts).toBeHidden();

    const second = await signIn(org, owner);
    try {
      await second.page.goto(at(web, org.slug).href);
      const secondShell = new Shell(second.page, web);
      const secondMenu = await secondShell.openAccountMenu();
      await secondShell.expectHelpShortcut(secondMenu, false);
      await second.page.keyboard.press("Escape");
      await expect(secondMenu).toBeHidden();
      await second.page.keyboard.press("?");
      await expect(secondShell.shortcuts()).toBeHidden();
    } finally {
      await second.page.context().close();
    }

    const reopened = await shell.openShortcuts();
    await shell.setSingleKeys(reopened, true);
    await signedIn.keyboard.press("Escape");
    await expect(reopened).toBeHidden();
    await signedIn.keyboard.press("?");
    await expect(shortcuts).toBeVisible();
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
    name: "Request emails",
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

async function expectAppearanceSettings(
  page: Page,
  openSecondPage: () => Promise<Page>,
  hasLive: boolean,
) {
  await expect(
    page.getByRole("heading", { name: "Theme", exact: true, level: 2 }),
  ).toBeVisible();
  for (const label of ["Motion", "Text size", "Always underline links"]) {
    await expect(page.getByText(label, { exact: true }).first()).toBeVisible();
  }
  const themeGroup = page.getByRole("radiogroup", {
    name: "Theme",
    exact: true,
  });
  const dark = themeGroup.getByRole("radio", { name: "Dark", exact: true });
  const system = themeGroup.getByRole("radio", {
    name: "Match my device",
    exact: true,
  });
  const second = await openSecondPage();
  try {
    await dark.click();
    await expect(page.getByText("Appearance saved.")).toBeVisible();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    if (hasLive)
      await expect(second.locator("html")).toHaveAttribute(
        "data-theme",
        "dark",
      );

    await page.reload();
    await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
    await expect(dark).toBeChecked();

    await system.click();
    await expect(page.getByText("Appearance saved.")).toBeVisible();
    await expect(page.locator("html")).not.toHaveAttribute("data-theme");
    if (hasLive)
      await expect(second.locator("html")).not.toHaveAttribute("data-theme");
  } finally {
    await second.context().close();
  }
}

test("web/people/members: Review a changed removal preview before removing a person", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  if (!test.needs("surface.server_settings")) return;
  if (
    !(await needsWithRefusals(
      { discovery, page, org: await target.makeOrg(1) },
      ...signInNeeds,
      "surface.web_api",
      ...agentNeeds,
    ))
  )
    return;
  if (!test.needs("surface.members")) return;
  const org = await target.makeOrg(1, { own: true, databaseAccounts: true });
  const response = await fetch(
    new URL("/v1/discovery", org.web ?? discovery.bases.web),
  );
  expect(response.ok).toBe(true);
  const db = discoverySchema.parse(await response.json());
  if (db.capabilities.flow_modes.session_token !== "run") {
    test
      .info()
      .annotations.push({
        type: "absent",
        description: "flow_modes.session_token.run",
      });
    return;
  }
  const admin = await signIn(org, personAt(org, 0));
  const person = await addDatabasePerson(admin, page, org);
  const member = await signIn(org, person);
  const space = await spaceWith(admin, `Removal review ${person.username}`, [
    [person, "contributor"],
  ]);
  const agent = await connect(org, person, "Planner");
  const people = `v1/namespaces/${org.slug}/people`;
  const roster = await asPerson(db, admin, `${people}?find=${person.username}`);
  const record = listPeople.answer
    .parse(await roster.json())
    .items.find(({ username }) => username === person.username);
  if (!record) throw new Error("The added person is missing from Members");
  const preview = await asPerson(db, admin, `${people}/${record.id}`, {
    method: "DELETE",
    headers: {
      "content-type": "application/json",
      "idempotency-key": newIdempotencyKey(),
    },
    body: JSON.stringify({ confirm: false }),
  });
  expect(preview.status).toBe(422);
  const { confirmation } = (await preview.json()) as { confirmation?: string };

  await admin.page.goto(
    at(db.bases.web, `${org.slug}/settings/members/${person.username}`).href,
  );
  await admin.page.getByRole("button", { name: "Remove…" }).click();
  const sheet = admin.page.getByRole("alertdialog", {
    name: "Remove Lee Park?",
  });
  const remove = sheet.getByRole("button", { name: /Remove Lee/u });
  await expect(remove).toBeEnabled();
  if (confirmation !== undefined) {
    await joinSpace(member, agent, space, "Planner");
    await remove.click();
    await expect(
      sheet.getByText("This changed since you opened it."),
    ).toBeVisible();
    await sheet.getByRole("button", { name: /Agent stops/u }).click();
    await expect(sheet.getByText("Planner", { exact: true })).toBeVisible();
  } else {
    test
      .info()
      .annotations.push({
        type: "compatibility",
        description: "Tokenless removal preview",
      });
  }
  await remove.click();
  await expect(
    admin.page.getByText("Former member", { exact: true }),
  ).toBeVisible();
});
