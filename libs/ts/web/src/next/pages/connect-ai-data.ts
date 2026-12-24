import { listAgents } from "../../api/agents";
import {
  getAccountJoinPrompt,
  getJoinPrompt,
  joinPromptTool,
  type JoinPromptTool,
} from "../../api/space-settings";
import { call, WebApiError } from "../../server/caller";
import { readAllSpaces } from "../../server/frame";
import { readNamespaces, type PageNamespace } from "../../server/namespace";
import {
  AccountStoreUnreachable,
  endSessionOnRefusal,
} from "../../server/session";

export type ConnectSpace = { id: string; slug: string; name: string };

export type ConnectState =
  | { readonly kind: "agents" }
  | { readonly kind: "card"; readonly space?: ConnectSpace }
  | {
      readonly kind: "next";
      readonly tool: JoinPromptTool;
      /** The space its message and prompt join; absent for a person in none. */
      readonly space?: ConnectSpace;
      readonly message?: string;
      readonly prompt?: string;
      readonly pluginRequest?: string;
    }
  | {
      readonly kind: "works";
      readonly agent: string;
      readonly space: ConnectSpace;
    };

export type Connect = {
  readonly namespace: {
    readonly id: string;
    readonly slug: string;
    readonly name: string;
    readonly kind: PageNamespace["kind"];
  };
  readonly state: ConnectState;
  /** The reader has no other namespace, so `/` cannot open a different one. */
  readonly onlyNamespace: boolean;
};

async function readConnectState(
  namespace: string,
): Promise<ConnectState | undefined> {
  const account = await call(getAccountJoinPrompt, { namespace });
  const spaces = account.in_space ? await readAllSpaces(namespace) : [];
  const space = spaces
    .filter(({ role }) => role !== "viewer")
    .sort((a, b) => a.name.localeCompare(b.name))[0];
  const mayConnect = space !== undefined || account.prompt !== null;
  // A Viewer's agent only reads, so nothing of it ever waits on them.
  if (!mayConnect) return undefined;
  if (account.connected_tool === null) return { kind: "card", space };

  const { items } = await call(listAgents, { namespace, limit: 100 });
  const working = items.filter(
    (agent) =>
      agent.connection !== "disconnected" &&
      agent.spaces.length + agent.private_spaces > 0,
  );
  const [first, ...rest] = working;
  if (first) {
    const only = first.spaces.length === 1 && first.private_spaces === 0;
    return rest.length === 0 && only && first.spaces[0]
      ? { kind: "works", agent: first.name, space: first.spaces[0] }
      : { kind: "agents" };
  }
  const tool = joinPromptTool.catch("other").parse(account.connected_tool);
  const answer = space
    ? await call(getJoinPrompt, { namespace, space: space.id, tool })
    : await call(getAccountJoinPrompt, { namespace, tool });
  return {
    kind: "next",
    tool,
    space,
    message: answer.connect_message ?? undefined,
    prompt: answer.prompt ?? undefined,
    pluginRequest: answer.plugin_request ?? undefined,
  };
}

/** What an empty page offers to connect the reader's AI; absent keeps the page's own words. */
export async function readConnect(
  address: string,
  namespace: PageNamespace,
): Promise<Connect | undefined> {
  try {
    // A renamed org's slug can pass to another; the ID stays this one.
    const state = await readConnectState(namespace.id);
    if (!state) return undefined;
    const onlyNamespace = (await readNamespaces()).length === 1;
    const { id, slug, name, kind } = namespace;
    return { namespace: { id, slug, name, kind }, state, onlyNamespace };
  } catch (error) {
    endSessionOnRefusal(error, address);
    if (
      error instanceof AccountStoreUnreachable ||
      error instanceof WebApiError
    )
      return undefined;
    throw error;
  }
}
