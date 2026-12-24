import { expect, test } from "../fixtures";
import {
  agentNeeds,
  cliRecord,
  joinSpace,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolWrite,
} from "../flows";

interface Goal {
  readonly id: string;
  readonly key: string;
  readonly state: string;
  readonly waiting: readonly { readonly request: { readonly key: string } }[];
  readonly confirmation: { readonly not_yet?: { reason: string } } | null;
}

test("core/spaces/goals: Confirm a goal from the CLI and answer Not yet on another", async ({
  target,
  discovery,
  page,
  signIn,
  connect,
}) => {
  const org = await target.makeOrg(1);
  const needs = [...signInNeeds, "surface.web_api", ...agentNeeds] as const;
  if (!(await needsWithRefusals({ discovery, page, org }, ...needs))) return;
  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `Goals ${person.username}`);
  const agent = await connect(org, person, "Writer");
  await joinSpace(session, agent, space, "Writer");
  const inSpace = ["--space", space.slug] as const;
  const show = async (key: string) =>
    cliRecord<Goal>(await session.cli.run("goal", "show", key, ...inSpace));
  const passed = async (outcome: string) => {
    const terms = ["--outcome", outcome, "--check", "It is live"];
    const goal = cliRecord<Goal>(
      await session.cli.run(
        ...["goal", "set", ...terms, "--due", "2099-12-31", ...inSpace],
      ),
    );
    toolRecord(await toolWrite(agent, "pursue_goal", { goal_id: goal.id }));
    const evidence = ["--evidence", "https://ci.example.com/runs/1"];
    cliRecord(
      await session.cli.run(
        ...["goal", "check", goal.key, "C-1", "--pass", ...evidence],
        ...["--wording-version", "1", ...inSpace],
      ),
    );
    return show(goal.key);
  };

  const launch = await passed("Launch the partner program");
  if (!test.needs("surface.achievement_requests")) {
    const refused = await session.cli.run(
      ...["goal", "not-yet", launch.key, "--reason", "Later", ...inSpace],
    );
    expect(refused.problem?.status).toBe(501);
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
