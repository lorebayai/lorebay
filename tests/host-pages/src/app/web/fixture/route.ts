import { endpoint } from "@lorebay/web/api";
import { WebApiError, call } from "@lorebay/web/server";
import { z } from "zod";

const extra = endpoint({
  method: "GET",
  path: "/v1/fixture/extra",
  surface: "fixture_extra",
  caller: "web_session",
  input: z.object({}),
  answer: z.object({ counter: z.number() }),
});

export async function GET() {
  try {
    await call(extra, {});
    return Response.json({ ok: true });
  } catch (error) {
    if (!(error instanceof WebApiError)) throw error;
    return Response.json({ kind: error.kind, members: error.members });
  }
}
