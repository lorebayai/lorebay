import "server-only";

export type { Capabilities } from "../api/discovery";
export type { Bases, Slots } from "../host";
export {
  readSignedOutLanguage,
  SignedOutLanguagePicker,
} from "../next/auth/signed-out-language";
export type * from "./auth";
export { ossAuth } from "./auth";
export {
  languageVendorCodes,
  type LanguageVendorCodes,
} from "../language-options";
export { check, type ConformanceCase } from "./conformance/cases";
export { webAuthCases, type WebAuthHarness } from "./conformance/web-auth";
export {
  webSessionCases,
  type WebSessionHarness,
} from "./conformance/web-session";
export { safeNext } from "./safe-next";
export * from "./session-cookie";
export { requestAddress, webAddress } from "./address";
export {
  call,
  clientAddress,
  stream,
  newIdempotencyKey,
  WebApiError,
} from "./caller";
export { checkConfig, getConfig, getHostConfig, type Config } from "./config";
export { deviceId, startDevice } from "./device";
export { readDiscovery } from "./discovery";
export { announceDeleted, type DeletedNotice } from "./deleted-notice";
export { freshChallengeCookie } from "./fresh-challenge";
export { coreRoles } from "./core-roles";
export { readFrame, type FrameData } from "./frame";
export { endedSignIn, gate, type GateAnswer } from "./gate";
export { DrawnNamespace } from "../next/layouts/current-namespace";
export {
  lostNamespaceMove,
  pageNamespace,
  readNamespaces,
  type PageNamespace,
} from "./namespace";
export {
  namespaceExportNavItems,
  namespaceExportRoute,
} from "./namespace-export";
export { createProxy } from "./proxy";
export {
  AccountStoreUnreachable,
  endSessionOnRefusal,
  getAccessToken,
  getViewer,
  requireViewer,
  sessionRefusalAddress,
  type Viewer,
} from "./session";
export {
  unsubscribe,
  unsubscribeToken,
  type UnsubscribeOutcome,
} from "./unsubscribe";
