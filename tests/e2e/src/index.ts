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
  changeProfile,
  cliItems,
  cliRecord,
  cliRefusal,
  cliSignInNeeds,
  createEntry,
  expectInboxOpens,
  expectProfileUnreleased,
  expectSignInRequired,
  httpRefusal,
  inboxAddress,
  joinSpace,
  needsAll,
  needsWithRefusals,
  onlyProposal,
  openInbox,
  openUnavailableInbox,
  personAt,
  proposeEntryChange,
  readNamespace,
  readProfile,
  showEntry,
  signInNeeds,
  signUpOffered,
  spaceWith,
  toolRecord,
  toolRefusal,
  toolWrite,
  waitForStartPage,
  type AddedRole,
  type EntryRecord,
  type NamespaceRecord,
  type ProfileRecord,
  type ProposalRecord,
  type RequestRecord,
  type Space,
  type TaskRecord,
  type TaskResultRecord,
} from "./flows";
export { McpAuthenticationChallenge, type Agent, type ToolResult } from "./mcp";
export {
  EmailLinkPage,
  ForgotPasswordPage,
  SignUpPage,
} from "./pages/account-entry";
export { CliCodePage } from "./pages/cli-code";
export { ConsentPage } from "./pages/consent";
export { expectGenericPage, expectLinkNotice } from "./pages/notices";
export { ProfileSettingsPage } from "./pages/profile-settings";
export { Shell } from "./pages/shell";
export { SignInPage } from "./pages/sign-in";
export { UnsubscribePage } from "./pages/unsubscribe";
export {
  coreTimers,
  type Authority,
  type CoreTimer,
  type Facts,
  type Mailbox,
  type Org,
  type OrgOptions,
  type Person,
  type Target,
} from "./target";
