import { host } from "@host";

import { routePath } from "../../routes";
import { webAddress } from "../../server/address";
import { unsubscribe, unsubscribeToken } from "../../server/unsubscribe";
import { emptyResponse, privateHeaders } from "./response";

const statuses = { done: 204, invalid: 404, unavailable: 503 } as const;

export async function POST(request: Request): Promise<Response> {
  const token = unsubscribeToken.safeParse(
    new URL(request.url).searchParams.get("token"),
  );
  if (!token.success) return emptyResponse(400);
  return emptyResponse(statuses[await unsubscribe(token.data)]);
}

export function GET(request: Request): Response {
  const page = webAddress(host.bases, routePath("unsubscribe"));
  const token = new URL(request.url).searchParams.get("token");
  if (token !== null) page.searchParams.set("token", token);
  return new Response(null, {
    status: 303,
    headers: { ...privateHeaders, Location: page.href },
  });
}
