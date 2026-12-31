import { formats } from "@lorebay/ui/format";
import { getLocale } from "next-intl/server";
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
  | {
      readonly kind: "card";
      readonly space?: ConnectSpace;
      readonly prompt?: string;
    }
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

type MemberSpaces = Awaited<ReturnType<typeof readAllSpaces>>;

async function readConnectState(
  namespace: string,
  known?: MemberSpaces,
): Promise<ConnectState | undefined> {
  const account = await call(getAccountJoinPrompt, { namespace });
  const spaces = account.in_space
    ? (known ?? (await readAllSpaces(namespace)))
    : [];
  const compare = formats(await getLocale()).compare;
  const space = spaces
    .filter(({ role }) => role !== "viewer")
    .sort((a, b) => compare(a.name, b.name))[0];
  const mayConnect = space !== undefined || account.prompt !== null;
  // A Viewer's agent only reads, so nothing of it ever waits on them.
  if (!mayConnect) return undefined;
  if (account.connected_tool === null) {
    const answer = space
      ? await call(getJoinPrompt, { namespace, space: space.id })
      : account;
    return { kind: "card", space, prompt: answer.prompt ?? undefined };
  }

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
  // With no tool named the server answers for the connected one, and records nothing.
  const answer = space
    ? await call(getJoinPrompt, { namespace, space: space.id })
    : account;
  if (answer.connected_tool === null)
    return { kind: "card", space, prompt: answer.prompt ?? undefined };
  const tool = joinPromptTool.catch("other").parse(answer.connected_tool);
  return {
    kind: "next",
    tool,
    space,
    message: answer.connect_message ?? undefined,
    prompt: answer.prompt ?? undefined,
    pluginRequest: answer.plugin_request ?? undefined,
  };
}

/** Returns for a read the page can do without, and throws anything else. */
function allowUnread(error: unknown, address: string): void {
  endSessionOnRefusal(error, address);
  if (error instanceof AccountStoreUnreachable || error instanceof WebApiError)
    return;
  throw error;
}

// Unknown reads as no, so the address names the namespace.
async function readOnlyNamespace(address: string, id: string) {
  try {
    const namespaces = await readNamespaces();
    return namespaces.length === 1 && namespaces[0]?.id === id;
  } catch (error) {
    allowUnread(error, address);
    return false;
  }
}

/** As `readConnect`, but a failed read answers "unread" and not absent. */
export async function tryReadConnect(
  address: string,
  namespace: PageNamespace,
  spaces?: MemberSpaces,
): Promise<Connect | "unread" | undefined> {
  try {
    // A renamed org's slug can pass to another; the ID stays this one.
    const state = await readConnectState(namespace.id, spaces);
    if (!state) return undefined;
    const onlyNamespace =
      state.kind === "card" && (await readOnlyNamespace(address, namespace.id));
    const { id, slug, name, kind } = namespace;
    return { namespace: { id, slug, name, kind }, state, onlyNamespace };
  } catch (error) {
    allowUnread(error, address);
    return "unread";
  }
}

/** What an empty page offers to connect the reader's AI; absent keeps the page's own words. */
export async function readConnect(
  address: string,
  namespace: PageNamespace,
): Promise<Connect | undefined> {
  const connect = await tryReadConnect(address, namespace);
  return connect === "unread" ? undefined : connect;
}
