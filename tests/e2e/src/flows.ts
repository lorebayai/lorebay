import { expect } from "@playwright/test";

import type { CliResult } from "./cli";
import type { Session } from "./fixtures";
import type { ToolResult } from "./mcp";
import type { Org, Person } from "./target";

/** The record a successful CLI command printed first. */
// eslint-disable-next-line @typescript-eslint/no-unnecessary-type-parameters -- The caller supplies the CLI record shape.
export function cliRecord<T>(result: CliResult): T {
  expect(result.problem).toBeUndefined();
  expect(result.exitCode).toBe(0);
  return result.output[0] as T;
}

/** Every item a successful CLI list printed, without its `next` line. */
export function cliItems<T>(result: CliResult): T[] {
  expect(result.problem).toBeUndefined();
  expect(result.exitCode).toBe(0);
  return result.output.filter(
    (line) => !(typeof line === "object" && line !== null && "next" in line),
  ) as T[];
}

/** The problem code of a CLI command the server refused. */
export function cliRefusal(result: CliResult): string | undefined {
  expect(result.exitCode).not.toBe(0);
  return result.problem?.code;
}

/** The structured content of a tool call that succeeded. */
// eslint-disable-next-line @typescript-eslint/no-unnecessary-type-parameters -- The caller supplies the MCP record shape.
export function toolRecord<T>(result: ToolResult): T {
  expect(result.isError ?? false).toBe(false);
  return result.structuredContent as T;
}

/** The refusal code of a tool call the server refused. */
export function toolRefusal(result: ToolResult): string | undefined {
  expect(result.isError).toBe(true);
  return (result.structuredContent as { code?: string } | undefined)?.code;
}

/** The org's person at `index`, for journeys that name each person. */
export function personAt(org: Org, index: number): Person {
  const person = org.people[index];
  if (!person) throw new Error(`makeOrg gave no person at ${String(index)}`);
  return person;
}

/** A space the journey made, as the CLI and MCP address it. */
export interface Space {
  readonly id: string;
  readonly slug: string;
}

/** A Space role a person joins with; `member set-role` raises one to admin. */
export type AddedRole = "contributor" | "viewer";

/** Creates a space as `owner`, then adds each member with their Space role. */
export async function spaceWith(
  owner: Session,
  name: string,
  members: readonly (readonly [Person, AddedRole])[] = [],
): Promise<Space> {
  const space = cliRecord<Space>(
    await owner.cli.run(
      "space",
      "create",
      "--name",
      name,
      "--summary",
      "Journey work",
    ),
  );
  for (const [person, role] of members) {
    const added = await owner.cli.run(
      "member",
      "add",
      person.username,
      "--role",
      role,
      "--space",
      space.slug,
    );
    cliRecord(added);
  }
  return space;
}
