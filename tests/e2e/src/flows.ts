import { randomUUID } from "node:crypto";

import { expect } from "@playwright/test";

import type { Capability } from "./capabilities";
import type { CliResult } from "./cli";
import { needs, type Session } from "./fixtures";
import type { Agent, ToolResult } from "./mcp";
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

/** Expects a CLI command the server refused to exit with a printed problem. */
export function cliRefusal(result: CliResult): void {
  expect(result.exitCode).not.toBe(0);
  expect(result.problem).toBeDefined();
}

/** The structured content of a tool call that succeeded. */
// eslint-disable-next-line @typescript-eslint/no-unnecessary-type-parameters -- The caller supplies the MCP record shape.
export function toolRecord<T>(result: ToolResult): T {
  expect(result.isError ?? false).toBe(false);
  return result.structuredContent as T;
}

/** Expects the tool's answer to report a refusal. */
export function toolRefusal(result: ToolResult): void {
  expect(result.isError).toBe(true);
}

/** Calls a write tool with a fresh idempotency key, as every write takes one. */
export function toolWrite(
  agent: Agent,
  tool: string,
  args: Record<string, unknown>,
): Promise<ToolResult> {
  return agent.call(tool, { ...args, idempotency_key: randomUUID() });
}

/** The capabilities `signIn` uses: the sign-in page with a password, and the CLI's device sign-in. */
export const signInNeeds = [
  "surface.sign_in",
  "sign_in_methods.password",
  "surface.cli_sign_in",
  "sign_in_methods.device_code",
] as const;

/** The capabilities `connect` and an agent's tool calls use. */
export const agentNeeds = ["surface.oauth", "surface.mcp"] as const;

/** Whether discovery lists every capability; each missing one is recorded as the journey's absent branch. */
export function needsAll(...capabilities: readonly Capability[]): boolean {
  return capabilities.map((capability) => needs(capability)).every(Boolean);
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

/** The task fields journeys read, as MCP prints them. */
export interface TaskRecord {
  readonly task_id: string;
  readonly key: string;
  readonly title: string;
  readonly state: string;
  readonly person: string;
  readonly holder: string | null;
  readonly agent_name: string | null;
  readonly state_reason: string | null;
  readonly result: string;
  readonly result_version: number;
}

/** One proposal of a Knowledge request. */
export interface ProposalRecord {
  readonly id: string;
  readonly revision: number;
}

/** The request fields journeys read, as MCP and the CLI print them. */
export interface RequestRecord {
  readonly id: string;
  readonly key: string;
  readonly proposals: readonly ProposalRecord[];
}

/** The only proposal of a request that asks for one change. */
export function onlyProposal(request: RequestRecord): ProposalRecord {
  expect(request.proposals).toHaveLength(1);
  const [proposal] = request.proposals;
  if (!proposal) throw new Error("The request has no proposal");
  return proposal;
}

/** A Knowledge entry's fields journeys read, as the CLI prints them. */
export interface EntryRecord {
  readonly id: string;
  readonly key: string;
  readonly version: number;
  readonly content: string;
}
