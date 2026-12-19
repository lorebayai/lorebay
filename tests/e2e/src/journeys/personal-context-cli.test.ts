import { expect, test } from "../fixtures";
import {
  cliRecord,
  needsWithRefusals,
  personAt,
  signInNeeds,
  spaceWith,
} from "../flows";

interface PersonalContextView {
  readonly revision: string;
  readonly text: string | null;
  readonly disclosure: string;
}

test("core/cli/cli: Read Personal context from a person's own sign-in and refuse a personal token", async ({
  target,
  discovery,
  page,
  signIn,
}) => {
  const org = await target.makeOrg(1);
  const surfaces = { discovery, page, org };
  if (!(await needsWithRefusals(surfaces, ...signInNeeds, "surface.web_api"))) {
    return;
  }

  const person = personAt(org, 0);
  const session = await signIn(org, person);
  const space = await spaceWith(session, `CliContext ${person.username}`);

  await test.step("read and save Personal context from the person's own sign-in", async () => {
    const empty = cliRecord<PersonalContextView>(
      await session.cli.run("context", "show", "--space", space.slug),
    );
    expect(empty.text).toBeNull();
    expect(empty.disclosure).toContain("Tools that post only to you");

    const saved = cliRecord<{ revision: string; changed: boolean }>(
      await session.cli.run(
        "context",
        "set",
        "--space",
        space.slug,
        "--revision",
        empty.revision,
        "--text",
        "Own sign-in preference",
      ),
    );
    expect(saved.changed).toBe(true);

    const read = cliRecord<PersonalContextView>(
      await session.cli.run("context", "show", "--space", space.slug),
    );
    expect(read.text).toBe("Own sign-in preference");
    expect(read.revision).toBe(saved.revision);
  });

  if (!(await needsWithRefusals(surfaces, "surface.tokens"))) {
    return;
  }
  // v1 #720 adds the personal-token refusal check when `tokens` is released.
});
