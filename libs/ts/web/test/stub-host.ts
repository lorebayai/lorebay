// TODO(#353): the real host replaces this test host.
import { coreRoles, type Host } from "../src/host";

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
  bases: {
    web: "https://lorebay.example.com",
    api: "https://lorebay.example.com/api",
    mcp: "https://lorebay.example.com/mcp",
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
