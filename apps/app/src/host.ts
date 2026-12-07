import { coreRoles, type Host } from "@lorebay/web";
import { getConfig } from "@lorebay/web/server";

// TODO(#353): ossSession and ossAuth replace these refusing adapters.
const refusal = {
  kind: "refused",
  code: "server.feature_unsupported",
  sentence: "This Lorebay server doesn't support this.",
} as const;

const refuse = () => Promise.resolve(refusal);
const rejectRefusal = () => {
  // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- Auth methods with a success-only return type reject with the refusal object.
  return Promise.reject(refusal);
};

export const host: Host = {
  brand: { name: "Lorebay" },
  // Config is read per request, never at build, so one build serves every environment.
  get bases() {
    return getConfig().bases;
  },
  session: {
    read: () => Promise.resolve({ kind: "signed_out" }),
    refresh: refuse,
    clear: () => ({ cookies: [], headers: {} }),
  },
  auth: {
    signIn: refuse,
    exchangeOidcCode: refuse,
    handOffSignUp: refuse,
    recover: refuse,
    verifySecondStep: refuse,
    readSecondStep: rejectRefusal,
    setUpSecondStep: refuse,
    newBackupCodes: refuse,
    turnOffSecondStep: refuse,
    signOut: rejectRefusal,
  },
  roles: coreRoles,
  slots: {},
  routes: [],
};
