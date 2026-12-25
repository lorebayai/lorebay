import { getPersonalContext } from "../../api/personal-context";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { getViewer } from "../../server/session";
import type { WebMessageKey } from "../../../messages";
import { emptyResponse, privateHeaders, readFailure } from "./response";

function problem(
  status: number,
  code: string,
  detail: string,
  messageKey?: WebMessageKey,
): Response {
  return Response.json(
    { code, detail, ...(messageKey ? { messageKey } : {}) },
    {
      status,
      headers: {
        ...privateHeaders,
        "Content-Type": "application/problem+json",
      },
    },
  );
}

export async function GET(request: Request): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const released = await readReleasedSurfaces();
    if (!isReleased("web", released) || !isReleased("space_pages", released)) {
      return emptyResponse(404);
    }
    const search = new URL(request.url).searchParams;
    if (
      [...search.keys()].some(
        (key) => key !== "namespace" && key !== "space",
      ) ||
      search.getAll("namespace").length !== 1 ||
      search.getAll("space").length !== 1 ||
      !liveSlug.safeParse(search.get("namespace")).success ||
      !liveSlug.safeParse(search.get("space")).success
    ) {
      return problem(
        422,
        "validation.failed",
        "Choose a space. Personal context always belongs to you.",
        "web.knowledge.refusal.chooseSpace",
      );
    }
    const namespace = search.get("namespace") ?? "";
    const space = search.get("space") ?? "";
    const answer = await call(getPersonalContext, { namespace, space });
    return Response.json(answer, { headers: privateHeaders });
  } catch (error) {
    if (
      error instanceof WebApiError &&
      error.kind === "problem" &&
      error.status < 500 &&
      error.status !== 401
    ) {
      return problem(
        error.status,
        error.code,
        error.detail ?? "Personal context is unavailable.",
        error.detail === undefined
          ? "web.knowledge.refusal.personalContextUnavailable"
          : undefined,
      );
    }
    return readFailure(error);
  }
}
