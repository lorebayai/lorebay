import "server-only";

import {
  createHash,
  createHmac,
  randomBytes,
  timingSafeEqual,
} from "node:crypto";

import { getConfig } from "./config";
import { sessionCookie } from "./session-cookie";

const fallbackSecret = randomBytes(32);

function proofKey(): Buffer | string {
  const configured = getConfig().actionsKey;
  return configured || fallbackSecret;
}

function sessionDigest(cookies: Readonly<Record<string, string>>): string {
  const prefix = `${sessionCookie}.`;
  const parts = Object.entries(cookies)
    .filter(
      ([name]) =>
        name === sessionCookie ||
        (name.startsWith(prefix) && /^\d+$/.test(name.slice(prefix.length))),
    )
    .sort(([left], [right]) => (left < right ? -1 : left > right ? 1 : 0));
  const hash = createHash("sha256");
  for (const [name, value] of parts) {
    hash.update(name);
    hash.update("=");
    hash.update(value);
    hash.update(";");
  }
  return hash.digest("hex");
}

/** Issues an HMAC proof binding a verified `caller.account_deleted` check to this exact account and session cookies. */
export function makeDeletedProof(
  accountId: string,
  cookies: Readonly<Record<string, string>>,
): string {
  return createHmac("sha256", proofKey())
    .update("account-deleted:")
    .update(accountId)
    .update(":")
    .update(sessionDigest(cookies))
    .digest("base64url");
}

/** Verifies a proof matches this exact account and session cookies. */
export function verifyDeletedProof(
  accountId: string,
  cookies: Readonly<Record<string, string>>,
  proof: string | undefined,
): boolean {
  if (!proof || !/^[A-Za-z0-9_-]+$/u.test(proof)) return false;
  const expected = Buffer.from(makeDeletedProof(accountId, cookies), "utf8");
  const actual = Buffer.from(proof, "utf8");
  return expected.length === actual.length && timingSafeEqual(expected, actual);
}
