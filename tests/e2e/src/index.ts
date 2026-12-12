export { isSignInFor, sameAddress } from "./address";
export type { Capability } from "./capabilities";
export type { Cli, CliProblem, CliResult } from "./cli";
export { coreConfig, type CoreConfigOptions } from "./config";
export {
  cliSetup,
  expect,
  needs,
  test,
  type Session,
  type TargetOptions,
} from "./fixtures";
export {
  agentNeeds,
  browserSignInNeeds,
  cliItems,
  cliRecord,
  cliRefusal,
  cliSignInNeeds,
  createEntry,
  expectInboxOpens,
  inboxAddress,
  needsAll,
  needsWithRefusals,
  onlyProposal,
  openInbox,
  personAt,
  proposeEntryChange,
  showEntry,
  signInNeeds,
  spaceWith,
  toolRecord,
  toolRefusal,
  toolWrite,
  waitForStartPage,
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
export { expectGenericPage, expectLinkNotice } from "./pages/notices";
export { Shell } from "./pages/shell";
export { SignInPage } from "./pages/sign-in";
export { UnsubscribePage } from "./pages/unsubscribe";
export type { Authority, Facts, Mailbox, Org, Person, Target } from "./target";
