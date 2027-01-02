import { randomUUID } from "node:crypto";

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
import { loginOf, type Org, type Person } from "../target";

interface RequestSummary {
  readonly id: string;
  readonly key: string;
  readonly short_link: string | null;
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
    rationale?: string;
  }[],
  batch?: { readonly token: string; readonly taskId: string },
): Promise<RequestSummary> {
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
          ...(batch && rule.rationale ? { rationale: rule.rationale } : {}),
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
  await signIn.submit(loginOf(person), person.password);
  await page.waitForURL((url) => !url.pathname.endsWith("/sign-in"));
}

test("core/spaces/knowledge: Keep Rule changes unapprovable when step-up is off", async ({
  target,
  discovery,
  openContext,
  signIn,
}) => {
  if (test.needs("surface.step_up")) return;
  const org = await target.makeOrg(1);
  const web = discovery.bases.web;

  const lead = personAt(org, 0);
  const session = await signIn(org, lead);
  const space = await spaceWith(session, `Rules off ${lead.username}`);
  const proposed = await proposeRules(web, org, space, session, [
    {
      path: "policies/release-gate.md",
      summary: "Release gate",
      content: "Every release passes CI.",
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

test.describe.serial("core/spaces/knowledge: Rule step-up page", () => {
  let org: Org;
  let web: string;
  let lead: Person;

  test.beforeAll(async ({ target, discovery }) => {
    org = await target.makeOrg(1);
    web = discovery.bases.web;
    lead = personAt(org, 0);
  });

  test("core/spaces/knowledge: Approve a Rule change from the link the CLI opens", async ({
    openContext,
    signIn,
  }) => {
    if (process.platform === "darwin") {
      test.info().annotations.push({
        type: "absent",
        description: "BROWSER override requires Linux",
      });
      return;
    }
    const session = await signIn(org, lead);
    const space = await spaceWith(session, `CLI step-up ${lead.username}`);
    const proposed = await proposeRules(web, org, space, session, [
      {
        path: "policies/cli-rule.md",
        summary: "CLI rule",
        content: "Approve Rule changes on the step-up page.",
      },
    ]);
    if (!test.needs("surface.step_up")) {
      await session.page.goto(new URL(proposed.short_link ?? "", web).href);
      await expect(
        session.page.getByText("Rule changes can't be approved here yet."),
      ).toBeVisible();
      return;
    }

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
      await signInPage.submit(loginOf(lead), lead.password);
      await page.waitForURL((url) => !url.pathname.endsWith("/sign-in"));
      await page.getByRole("button", { name: "Approve", exact: true }).click();
      await expect(page.getByText("Approved", { exact: true })).toBeVisible();
      const finished = await cliRun.wait();
      expect(finished.exitCode).toBe(0);
      expect(finished.stdout).toMatch(/on the step-up page/);
    } finally {
      cliRun.kill();
      await ctx.close();
    }
  });

  test("core/spaces/knowledge: Approve one Rule change and decline another in a batch", async ({
    signIn,
    connect,
  }) => {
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
    if (!test.needs("surface.step_up")) {
      await session.page.goto(new URL(proposed.short_link ?? "", web).href);
      await expect(
        session.page.getByText("Rule changes can't be approved here yet."),
      ).toHaveCount(1);
      return;
    }
    const page = session.page;
    await page.goto(
      new URL(`${proposed.short_link ?? ""}?from=Anything`, web).href,
    );
    const first = page.getByRole("group", { name: /\bfirst\b/i });
    const second = page.getByRole("group", { name: /\bsecond\b/i });
    await expect(
      first.getByLabel("Your password", { exact: true }),
    ).toHaveCount(0);
    await first.getByRole("button", { name: "Approve", exact: true }).click();
    await expect(page.getByText("Approved", { exact: true })).toBeVisible();
    await expect(page.getByText(/on the step-up page/)).toHaveCount(0);

    await second.getByRole("button", { name: "Decline", exact: true }).click();
    await second.getByRole("button", { name: "Decline", exact: true }).click();
    await expect(page.getByText("Declined", { exact: true })).toBeVisible();
    await expect(page.getByText(/Anything/)).toHaveCount(0);
  });

  test("requests: approve a change my agent asks for on the step-up page", async ({
    openContext,
    signIn,
    connect,
  }) => {
    const session = await signIn(org, lead);
    const spaceName = `Change ${lead.username}`;
    const space = await spaceWith(session, spaceName);
    const agent = await connect(org, lead, "Planner");
    await joinSpace(session, agent, space, "Planner");
    const renamed = `Renamed ${lead.username}`;
    const asked = toolRecord<{
      request: { id: string; key: string; short_link: string | null };
    }>(
      await toolWrite(agent, "ask_approval", {
        operation: "change_space",
        space_id: space.id,
        arguments: { name: renamed },
      }),
    );
    const shortLink = asked.request.short_link ?? "";
    expect(shortLink).toBeTruthy();
    const ctx = await openContext();
    try {
      const page = await ctx.newPage();
      await openShortLinkSignedOut(page, web, shortLink, lead);
      if (!test.needs("surface.step_up")) {
        await expect(page.getByRole("button", { name: "Approve" })).toHaveCount(
          0,
        );
        await expect(
          page.getByRole("button", { name: "Decline" }),
        ).toBeVisible();
        return;
      }
      await expect(
        page.getByRole("heading", { name: new RegExp(spaceName) }),
      ).toBeVisible();
      await expect(page.getByText(renamed)).toBeVisible();
      await page.getByRole("button", { name: "Approve", exact: true }).click();
      await expect(
        page.getByRole("heading", { name: "You approved this" }),
      ).toBeVisible();
      await expect(page.getByText("You approved it")).toBeVisible();
    } finally {
      await ctx.close();
    }
  });
});
