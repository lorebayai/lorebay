import "server-only";

import { getAccountJoinPrompt, getJoinPrompt } from "../api/space-settings";
import { call } from "./caller";
import { endSessionOnRefusal } from "./session";

/** What the join steps start from, or nothing when the read fails. */
export async function readInitialJoin(
  address: string,
  namespace: string,
  spaceId: string,
) {
  try {
    const answer = await call(getJoinPrompt, {
      namespace,
      space: spaceId,
    });
    if (answer.space.id !== spaceId) return undefined;
    return {
      spaceId,
      account: false,
      prompt: answer.prompt,
      mcpAddress: answer.mcp_address,
      connectedTool: answer.connected_tool,
      connectedTools:
        answer.connected_tools ??
        (answer.connected_tool ? [answer.connected_tool] : []),
      lastTool: answer.last_named_tool,
      pluginRequest: answer.plugin_request,
    };
  } catch (error) {
    endSessionOnRefusal(error, address);
    console.error(error);
    return undefined;
  }
}

export async function readInitialAccountJoin(
  address: string,
  namespace: string,
) {
  try {
    const answer = await call(getAccountJoinPrompt, { namespace });
    if (answer.prompt === null || answer.in_space) return undefined;
    return {
      spaceId: namespace,
      account: true,
      prompt: answer.prompt,
      mcpAddress: answer.mcp_address,
      connectedTool: answer.connected_tool,
      lastTool: answer.last_named_tool,
      pluginRequest: answer.plugin_request,
    };
  } catch (error) {
    endSessionOnRefusal(error, address);
    console.error(error);
    return undefined;
  }
}
