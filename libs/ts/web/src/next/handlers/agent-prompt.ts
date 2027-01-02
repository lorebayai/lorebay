import { z } from "zod";

import { agentPromptKind, getAgentPrompt } from "../../api/agents";
import { getNamespace } from "../../api/namespaces";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import {
  personalFrameMode,
  visibleModeEntries,
} from "../../server/frame-counts";
import { getViewer } from "../../server/session";
import { requestLocale } from "../../server/request-locale";
import { emptyResponse, privateHeaders, readFailure } from "./response";

const cleanText = z
  .string()
  .refine((value) => !value.includes("\0"))
  .optional();

const agentPromptQuery = z.object({
  namespace: liveSlug,
  agent: z.string().min(1),
  kind: agentPromptKind,
  task: cleanText,
  name: cleanText,
});

/** Serves an on-demand prompt lookup for one agent record. */
export async function GET(request: Request): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const params = new URL(request.url).searchParams;
    if (
      ["namespace", "agent", "kind", "task", "name"].some(
        (key) => params.getAll(key).length > 1,
      )
    ) {
      return emptyResponse(400);
    }
    const query = agentPromptQuery.safeParse(Object.fromEntries(params));
    if (!query.success) return emptyResponse(400);

    const discovery = await readDiscovery();
    const surfaces = new Set(discovery.surfaces);
    if (
      !isReleased("agent_view", surfaces) &&
      !isReleased("my_agents", surfaces)
    ) {
      return emptyResponse(404);
    }
    const record = await call(getNamespace, {
      namespace: query.data.namespace,
    });
    const mode = personalFrameMode(
      discovery,
      { ...record, permissions: new Set(record.permissions) },
      (await requestLocale(request.headers)) ?? "en",
    );
    const visible = visibleModeEntries(mode);
    if (
      visible &&
      !visible.includes("agent") &&
      !visible.includes("my_agents")
    ) {
      return emptyResponse(404);
    }

    try {
      const prompt = await call(getAgentPrompt, {
        namespace: record.id,
        agent: query.data.agent,
        kind: query.data.kind,
        ...(query.data.task !== undefined ? { task: query.data.task } : {}),
        ...(query.data.name !== undefined ? { name: query.data.name } : {}),
      });
      return Response.json(prompt, { headers: privateHeaders });
    } catch (error) {
      if (error instanceof WebApiError && error.status === 422) {
        return Response.json(
          {
            code: error.code,
            ...(error.detail ? { detail: error.detail } : {}),
            ...(error.fieldErrors ? { fieldErrors: error.fieldErrors } : {}),
          },
          { status: 422, headers: privateHeaders },
        );
      }
      if (error instanceof WebApiError && error.status === 404) {
        return Response.json(
          {
            code: error.code,
            ...(error.detail ? { detail: error.detail } : {}),
          },
          { status: 404, headers: privateHeaders },
        );
      }
      throw error;
    }
  } catch (error) {
    return readFailure(error);
  }
}
