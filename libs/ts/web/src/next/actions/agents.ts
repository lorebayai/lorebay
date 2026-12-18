"use server";

import { z } from "zod";

import {
  disconnectAgent,
  type DisconnectedAgentResponse,
} from "../../api/agents";
import { getNamespace } from "../../api/namespaces";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import {
  personalFrameMode,
  visibleModeEntries,
} from "../../server/frame-counts";
import { endSessionOnRefusal, requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const disconnectSchema = z.strictObject({
  namespace: liveSlug,
  agent: z.string().min(1),
  confirm: z.boolean(),
  sponsor: z.string().min(1).optional(),
  idempotencyKey: z.uuidv7(),
});

export async function disconnectAgentAction(
  input: z.input<typeof disconnectSchema>,
): Promise<ActionResult<DisconnectedAgentResponse>> {
  const checked = disconnectSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(
    async (): Promise<DisconnectedAgentResponse> => {
      const address = await requestAddress();
      await requireViewer(address);
      try {
        const [discovery, record] = await Promise.all([
          readDiscovery(),
          call(getNamespace, { namespace: payload.namespace }),
        ]);
        const released = new Set(discovery.surfaces);
        const mode = personalFrameMode(discovery, {
          ...record,
          permissions: new Set(record.permissions),
        });
        const visible = visibleModeEntries(mode);
        if (
          !isReleased("my_agents", released) ||
          (visible && !visible.includes("my_agents"))
        ) {
          throw new WebApiError(
            403,
            "access.denied",
            "problem",
            "Agents are unavailable here.",
          );
        }
      } catch (error) {
        endSessionOnRefusal(error, address);
        throw error;
      }
      return call(disconnectAgent, payload, { idempotencyKey });
    },
    "Couldn’t disconnect. Try again.",
  );
  if (result.ok) return result;
  return {
    ok: false,
    code: result.code,
    ...(result.detail ? { detail: result.detail } : {}),
  };
}
