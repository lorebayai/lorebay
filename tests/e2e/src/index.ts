export type { Capability } from "./capabilities";
export type { Cli, CliProblem, CliResult } from "./cli";
export { coreConfig, type CoreConfigOptions } from "./config";
export {
  expect,
  needs,
  test,
  type Session,
  type TargetOptions,
} from "./fixtures";
export {
  agentNeeds,
  cliItems,
  cliRecord,
  cliRefusal,
  createEntry,
  needsAll,
  needsWithRefusals,
  onlyProposal,
  personAt,
  proposeEntryChange,
  showEntry,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolRefusal,
  toolWrite,
  type AddedRole,
  type EntryRecord,
  type ProposalRecord,
  type RequestRecord,
  type Space,
  type TaskRecord,
} from "./flows";
export { McpAuthenticationChallenge, type Agent, type ToolResult } from "./mcp";
export { CliCodePage } from "./pages/cli-code";
export { ConsentPage } from "./pages/consent";
export { SignInPage } from "./pages/sign-in";
export type { Authority, Facts, Mailbox, Org, Person, Target } from "./target";
