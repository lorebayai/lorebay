import { cookies } from "next/headers";
import { NextResponse } from "next/server";

import { signOutChanges } from "../../server/sign-out";
import { emptyResponse, privateHeaders } from "./response";

export async function POST(request: Request): Promise<Response> {
  if (request.headers.get("X-Lorebay-Request") !== "1")
    return emptyResponse(403);

  const store = await cookies();
  const session = Object.fromEntries(
    store.getAll().map(({ name, value }) => [name, value]),
  );
  const changes = await signOutChanges(session);
  const response = new NextResponse(null, { status: 204 });
  for (const [name, value] of Object.entries(changes.headers))
    response.headers.set(name, value);
  response.headers.set("Cache-Control", privateHeaders["Cache-Control"]);
  for (const change of changes.cookies) response.cookies.set(change);
  return response;
}
