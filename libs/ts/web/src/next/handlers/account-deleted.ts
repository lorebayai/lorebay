import { host } from "@host";
import { cookies } from "next/headers";
import { NextResponse } from "next/server";
import { z } from "zod";

import {
  accountDeletedCookie,
  accountDeletedCookiePath,
} from "../../server/address";
import { emptyResponse, privateHeaders } from "./response";

const bodySchema = z.object({ accountId: z.string().min(1) });

/** Clears the one-time account-deleted completion cookie without rerendering the page. */
export async function POST(request: Request): Promise<Response> {
  if (request.headers.get("X-Lorebay-Request") !== "1") {
    return emptyResponse(403);
  }
  const parsed = bodySchema.safeParse(await request.json().catch(() => null));
  if (!parsed.success) return emptyResponse(400);
  const store = await cookies();
  const response = new NextResponse(null, { status: 204 });
  response.headers.set("Cache-Control", privateHeaders["Cache-Control"]);
  if (store.get(accountDeletedCookie)?.value === parsed.data.accountId) {
    response.cookies.set({
      name: accountDeletedCookie,
      value: "",
      httpOnly: true,
      sameSite: "lax",
      path: accountDeletedCookiePath(host.bases.web),
      maxAge: 0,
    });
  }
  return response;
}
