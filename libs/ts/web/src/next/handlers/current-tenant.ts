import { NextResponse } from "next/server";
import { z } from "zod";

import { readNamespaces } from "../../server/namespace";
import { getViewer } from "../../server/session";
import { cookieMaxAge, tenantCookie } from "../../server/session-cookie";
import { emptyResponse, privateHeaders, readFailure } from "./response";

const selection = z.strictObject({ id: z.string().min(1) });

export async function POST(request: Request): Promise<Response> {
  if (request.headers.get("X-Lorebay-Request") !== "1")
    return emptyResponse(403);

  try {
    if (!(await getViewer())) return emptyResponse(401);
    const body: unknown = await request.json().catch(() => undefined);
    const pick = selection.safeParse(body);
    if (!pick.success) return emptyResponse(400);

    const namespaces = await readNamespaces();
    if (!namespaces.some(({ id }) => id === pick.data.id))
      return emptyResponse(404);

    const response = new NextResponse(null, {
      status: 204,
      headers: privateHeaders,
    });
    response.cookies.set(tenantCookie, pick.data.id, {
      httpOnly: true,
      secure: true,
      sameSite: "lax",
      path: "/",
      maxAge: cookieMaxAge,
    });
    return response;
  } catch (error) {
    return readFailure(error);
  }
}
