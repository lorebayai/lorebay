import { randomUUID } from "node:crypto";

import { discoverySchema } from "@lorebay/web/api";
import type { Page } from "@playwright/test";

import { at } from "../address";
import { expect, test, type Session } from "../fixtures";
import {
  cliRecord,
  createEntry,
  joinSpace,
  personAt,
  spaceWith,
  toolRecord,
  toolWrite,
  type Space,
} from "../flows";
import { SignInPage } from "../pages/sign-in";
import type { Org, Person } from "../target";

interface ProposalSummary {
  readonly id: string;
  readonly key: string;
  readonly short_link: string | null;
}

interface RequestSummary {
  readonly id: string;
  readonly key: string;
  readonly short_link: string | null;
}

async function hasStepUpSurface(web: string): Promise<boolean> {
  const response = await fetch(new URL("/v1/discovery", web));
  if (!response.ok) return false;
  const discovery = discoverySchema.parse(await response.json());
  return discovery.surfaces.includes("step_up");
}

async function proposeRules(
  web: string,
  org: Org,
  space: Space,
  session: Session,
  rules: readonly {
    path: string;
    summary: string;
    content: string;
    rationale: string;
  }[],
  batch?: { readonly token: string; readonly taskId: string },
): Promise<ProposalSummary> {
  const entries = [];
  for (const rule of rules) {
    const entry = await createEntry(
      session,
      space,
      rule.path,
      rule.summary,
      rule.content,
    );
    entries.push({ entry, rule });
  }
  const token = batch?.token ?? (await session.cli.accessToken());
  const response = await fetch(
    at(
      web,
      `api/v1/namespaces/${org.slug}/spaces/${space.slug}/knowledge/propose`,
    ),
    {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        Authorization: `Bearer ${token}`,
        "Idempotency-Key": randomUUID().replace(/(.{14})./u, "$17"),
      },
      body: JSON.stringify({
        ...(batch ? { task_id: batch.taskId } : {}),
        proposals: entries.map(({ entry, rule }) => ({
          action: "change",
          target_key: entry.key,
          version: entry.version,
          rule: true,
          content: `${rule.content}\nUpdated for review.`,
          ...(batch ? { rationale: rule.rationale } : {}),
        })),
      }),
    },
  );
  if (!response.ok) {
    throw new Error(
      `propose failed: HTTP ${String(response.status)}: ${await response.text()}`,
    );
  }
  const body = (await response.json()) as {
    requests: { key: string; proposal_ids: string[] }[];
  };
  expect(body.requests[0]?.proposal_ids.length).toBe(rules.length);
  const key = body.requests[0]?.key;
  if (!key) throw new Error("Propose did not return a request key");
  const request = cliRecord<RequestSummary>(
    await session.cli.run("request", "show", key, "--space", space.slug),
  );
  return { id: request.id, key: request.key, short_link: request.short_link };
}

async function openShortLinkSignedOut(
  page: Page,
  web: string,
  shortLink: string,
  person: Person,
): Promise<void> {
  const signIn = new SignInPage(page, web);
  await signIn.expectRedirectFrom(new URL(shortLink, web));
  await signIn.submit(person.username, person.password);
  await page.waitForURL((url) => !url.pathname.endsWith("/sign-in"));
}

test("step-up off by default: Rule change link redirects and Knowledge Review keeps unsupported notice", async ({
  target,
  discovery,
  openContext,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const web = discovery.bases.web;
  if (await hasStepUpSurface(web)) {
    return;
  }
  const lead = personAt(org, 0);
  const session = await signIn(org, lead);
  const space = await spaceWith(session, `Rules off ${lead.username}`);
  const proposed = await proposeRules(web, org, space, session, [
    {
      path: "policies/release-gate.md",
      summary: "Release gate",
      content: "Every release passes CI.",
      rationale: "Keep default behavior unchanged.",
    },
  ]);
  expect(proposed.short_link).toBeTruthy();

  const ctx = await openContext();
  try {
    const page = await ctx.newPage();
    await openShortLinkSignedOut(page, web, proposed.short_link ?? "", lead);
    await expect(page).toHaveURL(new RegExp(`request=${proposed.key}`));
    await expect(
      page.getByText("Rule changes can't be approved here yet."),
    ).toBeVisible();
  } finally {
    await ctx.close();
  }
});

test.describe.serial("step-up on: Rule changes at the short link", () => {
  let org: Org;
  let web: string;
  let lead: Person;
  let stepUpAvailable = false;

  test.beforeAll(async ({ target, discovery }) => {
    org = await target.makeOrg(1, { stepUp: true });
    web = org.web ?? discovery.bases.web;
    lead = personAt(org, 0);
    stepUpAvailable = await hasStepUpSurface(web);
  });

  test("CLI approve opens the link, signed-out sign-in approves without password, and CLI prints receipt", async ({
    openContext,
    signIn,
  }) => {
    if (!stepUpAvailable) return;
    const session = await signIn(org, lead);
    const space = await spaceWith(session, `CLI step-up ${lead.username}`);
    const proposed = await proposeRules(web, org, space, session, [
      {
        path: "policies/cli-rule.md",
        summary: "CLI rule",
        content: "Approve Rule changes on the step-up page.",
        rationale: "Require confirmation before changing Rules.",
      },
    ]);

    const cliRun = await session.cli.spawnWithBrowser(
      "request",
      "approve",
      proposed.key,
      "--space",
      space.slug,
    );
    const ctx = await openContext();
    try {
      const page = await ctx.newPage();
      const signInPage = new SignInPage(page, web);
      await signInPage.expectRedirectFrom(new URL(cliRun.url));
      await signInPage.submit(lead.username, lead.password);
      await page.waitForURL((url) => !url.pathname.endsWith("/sign-in"));
      await page.getByRole("button", { name: "Continue to approval" }).click();
      await page.getByRole("button", { name: "Approve Rule" }).click();
      await expect(page.getByText(/on the step-up page/)).toBeVisible();
      const finished = await cliRun.wait();
      expect(finished.exitCode).toBe(0);
      expect(finished.stdout).toMatch(/on the step-up page/);
    } finally {
      cliRun.kill();
      await ctx.close();
    }
  });

  test("two Rule changes: wrong password refused, right password approves one, second asks again and declines", async ({
    signIn,
    connect,
  }) => {
    if (!stepUpAvailable) return;
    const session = await signIn(org, lead);
    const space = await spaceWith(session, `Two rules ${lead.username}`);
    const agent = await connect(org, lead, "RuleBatcher");
    await joinSpace(session, agent, space, "RuleBatcher");
    const { task_id } = toolRecord<{ task_id: string }>(
      await toolWrite(agent, "start_task", {
        space_id: space.id,
        title: "Propose two Rule changes",
      }),
    );
    const proposed = await proposeRules(
      web,
      org,
      space,
      session,
      [
        {
          path: "policies/first.md",
          summary: "First rule",
          content: "First rule text.",
          rationale: "Add first rule.",
        },
        {
          path: "policies/second.md",
          summary: "Second rule",
          content: "Second rule text.",
          rationale: "Add second rule.",
        },
      ],
      { token: agent.token, taskId: task_id },
    );
    const page = session.page;
    await page.goto(
      new URL(`${proposed.short_link ?? ""}?from=Anything`, web).href,
    );
    await page
      .getByRole("button", { name: "Continue to approval" })
      .first()
      .click();
    await page.getByRole("button", { name: "Approve Rule" }).click();
    const password = page.getByLabel("Password", { exact: true });
    await password.fill("definitely-wrong-password");
    await page.getByRole("button", { name: "Approve Rule" }).click();
    await expect(
      page.getByText("Nothing was sent. This request is still open."),
    ).toBeVisible();

    await password.fill(lead.password);
    await page.getByRole("button", { name: "Approve Rule" }).click();
    await expect(page.getByText("Approved")).toBeVisible();
    await expect(page.getByText(/on the step-up page/)).toHaveCount(0);

    await page.getByRole("button", { name: "Decline…" }).click();
    await page.getByRole("button", { name: "Decline Rule change" }).click();
    await expect(page.getByText("Declined")).toBeVisible();
    await expect(page.getByText(/Anything/)).toHaveCount(0);
  });

  test("unknown token still signs in and shows the generic not-found page", async ({
    openContext,
  }) => {
    if (!stepUpAvailable) return;
    const ctx = await openContext();
    try {
      const page = await ctx.newPage();
      const signInPage = new SignInPage(page, web);
      await signInPage.expectRedirectFrom(new URL("/r/zzzzzzzz", web));
      await signInPage.submit(lead.username, lead.password);
      await page.waitForURL((url) => !url.pathname.endsWith("/sign-in"));
      await expect(page).toHaveURL(/\/r\/zzzzzzzz/);
      await expect(
        page.getByRole("heading", {
          name: "This doesn’t exist or you don’t have access",
        }),
      ).toBeVisible();
    } finally {
      await ctx.close();
    }
  });

  test("Knowledge Review links to the step-up page and hides the unsupported notice", async ({
    signIn,
  }) => {
    if (!stepUpAvailable) return;
    const session = await signIn(org, lead);
    const space = await spaceWith(session, `Review link ${lead.username}`);
    const proposed = await proposeRules(web, org, space, session, [
      {
        path: "policies/review-link.md",
        summary: "Review link",
        content: "Navigate from Knowledge Review.",
        rationale: "Open the step-up page.",
      },
    ]);
    await session.page.goto(
      at(web, `${org.slug}/${space.slug}/knowledge?request=${proposed.key}`)
        .href,
    );
    await expect(
      session.page.getByText("Rule changes can't be approved here yet."),
    ).toHaveCount(0);
    await session.page
      .getByRole("button", { name: "Continue to approval" })
      .click();
    await session.page.getByRole("link", { name: "Approve Rule" }).click();
    await expect(session.page).toHaveURL(
      new RegExp(proposed.short_link ?? "/r/"),
    );
  });

  test("lockout shows when to try again after repeated wrong passwords", async ({
    signIn,
  }) => {
    if (!stepUpAvailable) return;
    const session = await signIn(org, lead);
    const space = await spaceWith(session, `Lockout ${lead.username}`);
    const proposed = await proposeRules(web, org, space, session, [
      {
        path: "policies/lockout.md",
        summary: "Lockout rule",
        content: "Trigger password lockout.",
        rationale: "Check lockout message.",
      },
    ]);
    await session.page.goto(new URL(proposed.short_link ?? "", web).href);
    await session.page
      .getByRole("button", { name: "Continue to approval" })
      .click();
    await session.page.getByRole("button", { name: "Approve Rule" }).click();
    const password = session.page.getByLabel("Password", { exact: true });
    for (let i = 0; i < 6; i += 1) {
      await password.fill(`wrong-password-${String(i)}`);
      await session.page.getByRole("button", { name: "Approve Rule" }).click();
      await expect(session.page.getByRole("alert")).toBeVisible();
      if (
        await session.page
          .getByText(/You can try again at /)
          .isVisible()
          .catch(() => false)
      ) {
        break;
      }
      await expect(
        session.page.getByRole("button", { name: "Approve Rule" }),
      ).toBeEnabled();
    }
    await expect(session.page.getByText(/You can try again at /)).toBeVisible();
  });
});
