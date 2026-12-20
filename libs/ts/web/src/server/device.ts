import "server-only";

import { AsyncLocalStorage } from "node:async_hooks";
import { randomBytes } from "node:crypto";
import { cookies } from "next/headers.js";

import { currentRequest } from "./request-scope";
import {
  cookieMaxAge,
  deviceCookie,
  type CookieChange,
} from "./session-cookie";

const startedDevice = new AsyncLocalStorage<string>();

export function validDeviceId(id: string | undefined): string | null {
  return id && /^[A-Za-z0-9_-]{43}$/.test(id) ? id : null;
}

/** Returns the device ID available to calls made by the current request. */
export async function deviceId(): Promise<string | null> {
  const started = startedDevice.getStore();
  if (started) return started;

  const request = currentRequest();
  if (request) return validDeviceId(request.cookies[deviceCookie]);
  return validDeviceId((await cookies()).get(deviceCookie)?.value);
}

/** Makes a new sign-in's device ID visible to every call in its async scope. */
export async function startDevice<T>(
  run: () => Promise<T>,
): Promise<{ result: T; change: CookieChange | null }> {
  if (await deviceId()) return { result: await run(), change: null };

  const value = randomBytes(32).toString("base64url");
  return {
    result: await startedDevice.run(value, run),
    change: {
      name: deviceCookie,
      value,
      maxAge: cookieMaxAge,
      httpOnly: true,
      secure: true,
      sameSite: "lax",
      path: "/",
    },
  };
}
