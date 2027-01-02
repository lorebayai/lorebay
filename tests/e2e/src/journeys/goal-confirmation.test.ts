import type { Discovery } from "@lorebay/web/api";
import type { Page } from "@playwright/test";

import { at } from "../address";
import { expect, test, type Session } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  expectInboxUnreleased,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolRefusal,
  toolWrite,
} from "../flows";
import type { Agent } from "../mcp";
import { InboxPage } from "../pages/inbox";
import { SignInPage } from "../pages/sign-in";
import { loginOf } from "../target";
import type { Org, Person, Target } from "../target";

interface Goal {
  readonly title: string;
  readonly short_link: string;
  readonly terms: { readonly checks: readonly { readonly id: string }[] };
  readonly id: string;
  readonly key: string;
  readonly state: string;
  readonly pursuer: { readonly agent: { readonly name: string } } | null;
  readonly waiting: readonly {
    readonly request: { readonly key: string; readonly id: string };
  }[];
  readonly confirmation: { readonly not_yet?: { reason: string } } | null;
}

async function setupGoalSpace(
  {
    target,
    discovery,
    page,
    signIn,
    connect,
  }: {
    target: Target;
    discovery: Discovery;
    page: Page;
    signIn: (org: Org, person: Person) => Promise<Session>;
    connect: (org: Org, person: Person, tool: string) => Promise<Agent>;
  },
  withReader = false,
) {
  const org = await target.makeOrg(withReader ? 2 : 1);
  const needs = [...signInNeeds, "surface.web_api", ...agentNeeds] as const;
  if (!(await needsWithRefusals({ discovery, page, org }, ...needs))) {
    return null;
  }
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(
    session,
    `Goals ${person.username}`,
    withReader ? [[personAt(org, 1), "viewer"]] : [],
  );
  const agent = await connect(org, person, "Writer");
  await joinSpace(session, agent, space, "Writer");
  const inSpace = ["--space", space.slug] as const;
  const show = async (key: string) =>
    cliRecord<Goal>(await session.cli.run("goal", "show", key, ...inSpace));
  const pursue = async (outcome: string) => {
    const terms = ["--outcome", outcome, "--check", "It is live"];
    const goal = cliRecord<Goal>(
      await session.cli.run(
        ...["goal", "set", ...terms, "--due", "2099-12-31", ...inSpace],
      ),
    );
    toolRecord(await toolWrite(agent, "pursue_goal", { goal_id: goal.id }));
    return goal;
  };
  const passed = async (outcome: string) => {
    const goal = await pursue(outcome);
    const evidence = ["--evidence", "https://ci.example.com/runs/1"];
    cliRecord(
      await session.cli.run(
        ...["goal", "check", goal.key, "C-1", "--pass", ...evidence],
        ...["--wording-version", "1", ...inSpace],
      ),
    );
    return show(goal.key);
  };
  return { org, person, session, agent, space, inSpace, show, passed, pursue };
}

test("web/catch-up/inbox: Owner declines, then approves a goal change in the Inbox", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx) return;
  const { org, session, agent, space, inSpace, show } = ctx;
  const web = org.web ?? discovery.bases.web;
  const tab = session.page;
  if (!test.needs("surface.inbox")) {
    await expectInboxUnreleased(tab, web, org.slug);
    return;
  }
  const goal = cliRecord<Goal>(
    await session.cli.run(
      "goal",
      "set",
      "--outcome",
      "Launch the partner program",
      "--check",
      "The program is live",
      "--due",
      "2099-12-31",
      ...inSpace,
    ),
  );
  const propose = async (title: string, version = 1) => {
    const proposed = toolRecord<Goal>(
      await toolWrite(agent, "propose_goal_change", {
        goal_id: goal.id,
        version,
        title,
        rationale: "Give the launch a clearer name",
      }),
    );
    const request = proposed.waiting[0]?.request;
    if (!request) throw new Error("Expected a goal change request");
    return request.key;
  };
  const inbox = new InboxPage(tab, web);
  const pane = tab.getByLabel("Selected record");
  const declined = await propose("Partner program pilot");
  await inbox.open(org.slug, "waiting");
  await inbox.select(goal.title);
  await expect(
    pane.getByRole("region", { name: "Proposed goal change" }),
  ).toContainText(
    /Give the launch a clearer name[\s\S]*Title: Launch the partner program → Partner program pilot/u,
  );
  await inbox.decide("Decline");
  await pane
    .getByRole("textbox", { name: "Why decline?" })
    .fill("This launch is for all partners.");
  await inbox.decide("Decline");
  await expect(pane.getByText(/\bdeclined\b/iu).first()).toBeVisible();
  expect(
    cliRecord(await session.cli.run("request", "show", declined, ...inSpace)),
  ).toMatchObject({ resolution: { decision: "decline_goal" } });
  expect((await show(goal.key)).title).toBe(goal.title);

  const approved = await propose("Partner program rollout");
  await tab.goto(
    at(web, `${org.slug}/${space.slug}/requests/${approved}`).href,
  );
  await expect(
    pane.getByText(`Title: ${goal.title} → Partner program rollout`),
  ).toBeVisible();
  await inbox.revealAndDecide("Approve");
  await expect(pane.getByText(/\bapproved\b/iu).first()).toBeVisible();
  expect((await show(goal.key)).title).toBe("Partner program rollout");

  await propose("Partner program expansion", 2);
  await inbox.open(org.slug, "waiting");
  await expect(
    pane.getByText(/Title:.*Partner program expansion/u),
  ).toBeVisible();
  cliRecord(
    await session.cli.run(
      "goal",
      "change",
      goal.key,
      "--due",
      "2099-12-25",
      ...inSpace,
    ),
  );
  if (!test.needs("surface.live")) await inbox.revealAndDecide("Approve");
  await expect(
    pane.getByText(`Out of date · ${goal.key} is at terms v3`, {
      exact: true,
    }),
  ).toBeVisible();
  await expect(pane.getByText("On the web", { exact: true })).toHaveCount(0);
  await expect(
    pane.getByRole("button", { name: /Approve|Decline/u }),
  ).toHaveCount(0);
});

test("core/spaces/goals: Confirm a goal from the CLI and answer Not yet on another", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx) return;
  const { session, inSpace, show, passed } = ctx;
  const launch = await passed("Launch the partner program");
  if (!test.needs("surface.achievement_requests")) {
    const waiting = await session.cli.run(
      ...["goal", "not-yet", launch.key, "--reason", "Later", ...inSpace],
    );
    expect(waiting.exitCode).toBe(5);
    expect(waiting.problem).toBeUndefined();
    expect(waiting.output[0]).toMatchObject({ outcome: "waiting" });
    return;
  }
  const request = launch.waiting[0]?.request.key ?? "";
  const asked = cliRecord<{ verb: string }>(
    await session.cli.run("request", "show", request, ...inSpace),
  );
  expect(asked.verb).toBe("decide");
  cliRecord(
    await session.cli.run("request", "confirm", request, "--yes", ...inSpace),
  );
  expect((await show(launch.key)).state).toBe("achieved");

  const next = await passed("Publish the EU page");
  cliRecord(
    await session.cli.run(
      ...["goal", "not-yet", next.key, "--reason", "Not live yet", ...inSpace],
    ),
  );
  const answered = await show(next.key);
  expect(answered.confirmation?.not_yet?.reason).toBe("Not live yet");
});

test("web/spaces/goals: Confirmation stays in place while checking a lost reply", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  if (
    !test.needs("surface.space_pages") ||
    !test.needs("surface.achievement_requests")
  )
    return;
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx) return;
  const { org, session, space, passed } = ctx;
  const goal = await passed("Publish the release notes");
  expect(goal.waiting.length).toBeGreaterThan(0);
  const tab = session.page;
  await tab.setViewportSize({ width: 390, height: 844 });
  await tab.goto(
    at(
      org.web ?? discovery.bases.web,
      `${org.slug}/${space.slug}/goals/${goal.key}`,
    ).href,
  );
  const notYet = tab.getByRole("button", { name: "Not yet", exact: true });
  const confirm = tab.getByRole("button", { name: "Confirm", exact: true });
  const decisionButtons = notYet.locator("..");
  const reason = "The final accessibility check is tomorrow.";
  const release = Promise.withResolvers<undefined>();
  let key: string | undefined;
  await tab.route("**/*", async (route) => {
    const request = route.request();
    const body = request.headers()["next-action"] && request.postData();
    if (!key && body?.includes(`"reason":"${reason}"`)) {
      key = /"idempotencyKey":"([^"]+)"/u.exec(body)?.[1];
      await route.abort("connectionreset");
      return;
    }
    if (key && body?.includes(`"key":"${key}"`)) await release.promise;
    await route.fallback();
  });
  try {
    await notYet.click();
    const dialog = tab.getByRole("dialog");
    await dialog.getByRole("textbox", { name: "What remains?" }).fill(reason);
    await dialog.getByRole("button", { name: "Keep goal open" }).click();
    await expect(
      dialog.getByText(/Checking whether your decision reached/u),
    ).toBeVisible();
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(
      decisionButtons.getByText(/Checking whether your decision reached/u),
    ).toBeVisible();
    await expect(tab.locator("[data-waiting-title]")).toBeVisible();
    await expect(notYet).toBeDisabled();
    await expect(confirm).toBeDisabled();
  } finally {
    release.resolve(undefined);
  }
  await expect(
    decisionButtons.getByText("Your decision didn’t arrive. Choose again."),
  ).toBeVisible();
  await expect(notYet).toBeEnabled();
  await expect(confirm).toBeEnabled();
  await tab.unrouteAll({ behavior: "wait" });
});

test("core/spaces/goals: Relay a goal confirmation and undo it with Not me", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx || !test.needs("surface.achievement_requests")) return;
  const { org, person, session, space, inSpace, show, passed } = ctx;
  const relay = await connect(org, person, "Relay");
  await joinSpace(session, relay, space, "Relay");
  const claimed = await passed("Verify claimed relay refusal");
  toolRefusal(await toolWrite(relay, "confirm_goal", { goal_id: claimed.id }));

  const evidence = ["--evidence", "https://ci.example.com/runs/2"];
  cliRecord(
    await session.cli.run(
      ...["goal", "check", claimed.key, "C-1", "--pass", ...evidence],
      ...["--wording-version", "1", ...inSpace],
    ),
  );
  const errJson = (res: { readonly content: readonly unknown[] }) =>
    JSON.parse((res.content[0] as { text: string }).text) as Record<
      string,
      unknown
    >;
  const preview = errJson(
    await toolWrite(relay, "confirm_goal", { goal_id: claimed.id }),
  );
  const revision = (preview.preview as readonly { revision: number }[])[0]
    ?.revision;
  toolRecord(
    await toolWrite(relay, "confirm_goal", {
      goal_id: claimed.id,
      revision,
      confirm: true,
      quote: "Confirm it.",
    }),
  );
  expect((await show(claimed.key)).state).toBe("achieved");

  const req = claimed.waiting[0]?.request;
  if (!req) throw new Error("Expected open Achievement request");
  const shown = cliRecord<{ resolution: { not_me: { decision: string } } }>(
    await session.cli.run("request", "show", req.key, ...inSpace),
  );
  const notMeArgs = {
    request_id: req.id,
    decision: shown.resolution.not_me.decision,
  };
  const takeBack = errJson(await toolWrite(relay, "not_me_request", notMeArgs));
  toolRecord(
    await toolWrite(relay, "not_me_request", {
      ...notMeArgs,
      confirm: true,
      preview: takeBack.preview,
      quote: "Not me.",
    }),
  );
  const restored = await show(claimed.key);
  expect(restored.state).toBe("active");
  expect(restored.pursuer?.agent.name).toBe("Writer");
});

async function claimedGoal(
  session: Session,
  agent: Agent,
  inSpace: readonly string[],
) {
  const goal = cliRecord<Goal>(
    await session.cli.run(
      "goal",
      "set",
      "--outcome",
      "Publish the partner launch",
      "--check",
      "The launch page is live",
      "--due",
      "2099-12-31",
      ...inSpace,
    ),
  );
  toolRecord(await toolWrite(agent, "pursue_goal", { goal_id: goal.id }));
  toolRecord(
    await toolWrite(agent, "add_finding", {
      goal_id: goal.id,
      check_id: goal.terms.checks[0]?.id,
      verdict: "pass",
      evidence: "https://ci.example.com/runs/42",
    }),
  );
  return goal;
}

test("core/spaces/goals: Confirm a goal on claimed passes through the step-up page", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx) return;
  const { session, agent, inSpace, show } = ctx;
  const goal = await claimedGoal(session, agent, inSpace);
  if (!test.needs("surface.achievement_requests")) return;
  if (!test.needs("surface.step_up")) {
    const waiting = await session.cli.run(
      "goal",
      "confirm",
      goal.key,
      "--no-wait",
      ...inSpace,
    );
    expect(waiting.exitCode).toBe(5);
    return;
  }
  const waiting = await session.cli.spawnWithBrowser(
    "goal",
    "confirm",
    goal.key,
    ...inSpace,
  );
  try {
    await session.page.goto(waiting.url);
    await session.page
      .getByRole("checkbox", { name: "Pass this check" })
      .check();
    await session.page
      .getByRole("button", { name: "Confirm", exact: true })
      .click();
    await expect(
      session.page.getByText("Goal confirmed achieved"),
    ).toBeVisible();
    const decided = await waiting.wait();
    expect(decided.exitCode).toBe(0);
    expect(decided.stdout).toMatch(/confirmed by .+ on the step-up page/);
    expect((await show(goal.key)).state).toBe("achieved");
  } finally {
    waiting.kill();
  }
});

test("core/spaces/goals: Approve a check-rewording goal change from Inbox hand-off and CLI", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx || !test.needs("surface.inbox") || !test.needs("surface.step_up"))
    return;
  const { org, session, agent, inSpace, show } = ctx;
  const web = org.web ?? discovery.bases.web;
  const goal = cliRecord<Goal>(
    await session.cli.run(
      "goal",
      "set",
      "--outcome",
      "Launch the partner page",
      "--check",
      "The page is live",
      "--due",
      "2099-12-31",
      ...inSpace,
    ),
  );
  const proposed = toolRecord<Goal>(
    await toolWrite(agent, "propose_goal_change", {
      goal_id: goal.id,
      version: 1,
      rationale: "Name the verification check explicitly",
      checks: [
        {
          check: "C-1",
          wording: { parts: [{ inferred: "The page is live and verified" }] },
        },
      ],
    }),
  );
  const inbox = new InboxPage(session.page, web);
  const pane = session.page.getByLabel("Selected record");
  await inbox.open(org.slug, "waiting");
  await inbox.select(goal.title);
  await expect(
    pane.getByText(/fresh sign-in on the step-up page/u),
  ).toBeVisible();
  await expect(
    pane.getByRole("link", { name: "Continue to approval" }),
  ).toBeVisible();
  await expect(
    pane.getByRole("button", { name: "Decline", exact: true }),
  ).toBeVisible();
  const request = proposed.waiting[0]?.request;
  if (!request) throw new Error("Expected a goal change request");
  await session.cli.run("request", "show", request.key, ...inSpace);
  const waiting = await session.cli.spawnWithBrowser(
    "goal",
    "approve",
    goal.key,
    ...inSpace,
  );
  try {
    await session.page.goto(waiting.url);
    await expect(
      session.page.getByText(/Name the verification check explicitly/),
    ).toBeVisible();
    await session.page
      .getByRole("button", { name: "Approve", exact: true })
      .click();
    await expect(session.page.getByText("Goal change approved")).toBeVisible();
    const decided = await waiting.wait();
    expect(decided.exitCode).toBe(0);
    expect(decided.stdout).toContain(
      `approved · change of ${goal.key} at version 1 by `,
    );
    expect(decided.stdout).toContain(" on the step-up page");
    expect((await show(goal.key)).state).toBe("active");
  } finally {
    waiting.kill();
  }
});

test("core/spaces/goals: Approve a proposed goal directly on its step-up link", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx || !test.needs("surface.step_up")) return;
  const { session, agent, space, inSpace, show } = ctx;
  const proposed = toolRecord<Goal & { key: string }>(
    await toolWrite(agent, "propose_goal", {
      space_id: space.id,
      title: "Autumn partner guide",
      outcome: { parts: [{ inferred: "Ship the autumn partner guide" }] },
      checks: [
        { wording: { parts: [{ inferred: "The guide is published" }] } },
      ],
      due: "2099-12-31",
    }),
  );
  const reqKey = proposed.waiting[0]?.request.key ?? "";
  const req = cliRecord<{ short_link: string }>(
    await session.cli.run("request", "show", reqKey, ...inSpace),
  );
  await session.page.goto(req.short_link);
  await expect(
    session.page.getByText("Ship the autumn partner guide"),
  ).toBeVisible();
  await session.page
    .getByRole("button", { name: "Approve", exact: true })
    .click();
  await expect(session.page.getByText("Goal approved")).toBeVisible();
  await expect(
    session.page.getByText("on the web", { exact: false }),
  ).toBeVisible();
  expect((await show(proposed.key)).state).toBe("active");
});

test("web/spaces/goals: Owner confirms independent passes at the goal short link", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx) return;
  const { session, agent, passed, show } = ctx;
  const tab = session.page;
  const goal = await passed("Open the support desk");
  if (
    test.needs("surface.achievement_requests") ||
    !test.needs("surface.step_up")
  ) {
    await tab.goto(goal.short_link);
    await expect(tab).toHaveURL(
      (url) => url.pathname !== new URL(goal.short_link).pathname,
    );
    await expect(
      tab.getByRole("heading", { name: goal.title, exact: true }),
    ).toBeVisible();
    return;
  }
  const arrivals = toolRecord<{ items: { words: string }[] }>(
    await agent.call("list_arrivals"),
  );
  expect(
    arrivals.items.some(
      ({ words }) =>
        words.includes(goal.short_link) &&
        words.includes(`The check of ${goal.key} passes independently.`),
    ),
  ).toBe(true);
  await tab.goto(goal.short_link);
  await tab.getByRole("button", { name: "See details" }).click();
  await expect(
    tab.getByRole("link", { name: "https://ci.example.com/runs/1" }),
  ).toBeVisible();
  await tab.getByRole("button", { name: "Confirm", exact: true }).click();
  await expect(tab.getByText("You confirmed it")).toBeVisible();
  await expect(tab.getByText("Led this goal")).toBeVisible();
  await expect(tab).toHaveURL(goal.short_link);
  expect((await show(goal.id)).state).toBe("achieved");
});

test("web/spaces/goals: Owner answers Not yet at the goal short link", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  if (
    test.needs("surface.achievement_requests") ||
    !test.needs("surface.step_up")
  )
    return;
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx) return;
  const { session, passed, show } = ctx;
  const tab = session.page;
  const goal = await passed("Ship the revised price page");
  await tab.goto(goal.short_link);
  const stale = await tab.context().newPage();
  await stale.goto(goal.short_link);
  const staleConfirm = stale.getByRole("button", {
    name: "Confirm",
    exact: true,
  });
  await expect(staleConfirm).toBeVisible();
  await tab.getByRole("button", { name: "Not yet", exact: true }).click();
  const reason = "The annual price still needs correction.";
  await tab.getByRole("textbox", { name: "What is missing?" }).fill(reason);
  await tab.getByRole("button", { name: "Send", exact: true }).click();
  await expect(
    tab.getByRole("heading", { name: reason, exact: false }),
  ).toBeVisible();
  await expect(tab.getByText("Then asks you again")).toBeVisible();
  await expect(tab).toHaveURL(goal.short_link);
  await staleConfirm.click();
  await expect(
    stale.getByRole("heading", { name: reason, exact: false }),
  ).toBeVisible();
  await expect(stale.getByRole("link", { name: "See goal" })).toBeVisible();
  await expect(stale.getByRole("main").getByRole("alert")).toHaveCount(0);
  await expect(stale).toHaveURL(goal.short_link);
  await stale.close();
  expect(await show(goal.id)).toMatchObject({
    state: "active",
    confirmation: { not_yet: { reason } },
  });
});

test("web/spaces/goals: Password sign-in carries proof to the goal short link", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
  openContext,
}) => {
  if (
    test.needs("surface.achievement_requests") ||
    !test.needs("surface.step_up")
  )
    return;
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx) return;
  const { org, person, session, agent, inSpace, show } = ctx;
  const goal = await claimedGoal(session, agent, inSpace);
  const browser = await openContext();
  const tab = await browser.newPage();
  const signInPage = new SignInPage(tab, org.web ?? discovery.bases.web);
  await signInPage.expectRedirectFrom(new URL(goal.short_link));
  await signInPage.submit(loginOf(person), person.password);
  await tab.getByRole("button", { name: "Yes, ready" }).click();
  await tab.getByRole("button", { name: "Confirm", exact: true }).click();
  await expect(tab.getByText("You confirmed it")).toBeVisible();
  await expect(tab).toHaveURL(goal.short_link);
  expect((await show(goal.id)).state).toBe("achieved");
});

test("web/spaces/goals: Owner retries a password at the goal short link", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  if (
    test.needs("surface.achievement_requests") ||
    !test.needs("surface.step_up") ||
    process.env.LOREBAY_E2E_SIGN_IN_FRESH_FOR !== "0s"
  )
    return;
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx) return;
  const { person, session, agent, inSpace, show } = ctx;
  const goal = await claimedGoal(session, agent, inSpace);
  const tab = session.page;
  await tab.goto(goal.short_link);
  await tab.getByRole("button", { name: "Yes, ready" }).click();
  const confirm = tab.getByRole("button", { name: "Confirm", exact: true });
  await confirm.click();
  const password = tab.getByLabel("Your password", { exact: true });
  await password.fill(`${person.password}x`);
  await confirm.click();
  await expect(password).toHaveAccessibleDescription(
    /password doesn't match/iu,
  );
  await expect(tab).toHaveURL(goal.short_link);
  expect((await show(goal.id)).state).toBe("active");
  await password.fill(person.password);
  await confirm.click();
  await expect(tab.getByText("You confirmed it")).toBeVisible();
  await expect(tab).toHaveURL(goal.short_link);
  expect((await show(goal.id)).state).toBe("achieved");
});

test("web/spaces/goals: Goal short links leave decisions to the owner of a waiting goal", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const ctx = await setupGoalSpace(
    { target, discovery, page, signIn, connect },
    true,
  );
  if (!ctx) return;
  const waiting = await ctx.passed("Open the partner help desk");
  const other = await signIn(ctx.org, personAt(ctx.org, 1));
  await other.page.goto(waiting.short_link);
  await expect(
    other.page.getByRole("heading", { name: waiting.title, exact: true }),
  ).toBeVisible();
  await expect(
    other.page.getByRole("heading", { name: /^Is .* reached\?$/u }),
  ).toHaveCount(0);

  const active = await ctx.pursue("Publish the integration guide");
  await ctx.session.page.goto(active.short_link);
  await expect(
    ctx.session.page.getByRole("heading", { name: active.title, exact: true }),
  ).toBeVisible();
  await expect(
    ctx.session.page.getByRole("heading", { name: /^Is .* reached\?$/u }),
  ).toHaveCount(0);
});

test("web/spaces/goals: A changed check closes the decision on its short link", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  if (
    test.needs("surface.achievement_requests") ||
    !test.needs("surface.step_up")
  )
    return;
  const ctx = await setupGoalSpace({
    target,
    discovery,
    page,
    signIn,
    connect,
  });
  if (!ctx) return;
  const tab = ctx.session.page;
  const cases = [
    {
      title: "Publish the revised support hours",
      change: (key: string) => [
        "goal",
        "check",
        key,
        "C-1",
        "--fail",
        "--wording-version",
        "1",
        "--note",
        "The published hours are out of date.",
      ],
    },
    {
      title: "Publish the holiday support hours",
      change: (key: string) => [
        "goal",
        "change",
        key,
        "--edit-check",
        "C-1",
        "--wording",
        "The holiday hours are published and verified.",
      ],
    },
  ];
  for (const { title, change } of cases) {
    await test.step(title, async () => {
      const goal = await ctx.passed(title);
      await tab.goto(goal.short_link);
      const confirm = tab.getByRole("button", { name: "Confirm", exact: true });
      await expect(confirm).toBeVisible();
      cliRecord(await ctx.session.cli.run(...change(goal.key), ...ctx.inSpace));
      await confirm.click();
      await expect(
        tab.getByRole("heading", { name: goal.title, exact: true }),
      ).toBeVisible();
      await expect(tab.getByText("A check no longer passes.")).toBeFocused();
      await expect(tab.getByRole("link", { name: "See goal" })).toBeVisible();
      await expect(tab.locator("main")).not.toContainText(goal.key);
      await expect(tab.locator("main")).not.toContainText("C-1");
      await expect(tab).toHaveURL(goal.short_link);
      expect((await ctx.show(goal.id)).state).toBe("active");
    });
  }
});
