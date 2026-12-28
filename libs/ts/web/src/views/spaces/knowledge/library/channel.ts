/** A version's approval channel from the API. */
export type ProvenanceChannel = {
  code: string;
  values: Record<string, unknown>;
  words: string;
};

export type ChannelSelect =
  | "web"
  | "stepUp"
  | "stepUpTool"
  | "cli"
  | "cliDevice"
  | "chatRelay"
  | "cliRelay"
  | "other"
  | "none";

export type ChannelArguments = {
  channel: ChannelSelect;
  tool: string;
  device: string;
  agent: string;
  custom: string;
};

const isolate = (value: string) => `\u2068${value}\u2069`;

function textValue(values: Record<string, unknown>, key: string) {
  const value = values[key];
  if (typeof value !== "string") return undefined;
  const trimmed = value.trim();
  return trimmed || undefined;
}

// Matches Core's `tool_base_name`, so the web and the server name the same actors.
function toolBaseName(vendor: string) {
  const base = /^(.*) \([^()]*\)$/.exec(vendor)?.[1]?.trimEnd();
  return base && !(base.startsWith("(") && base.endsWith(")")) ? base : vendor;
}

// An agent named after its tool is named once; tools add a bracketed part to their names.
function relayer(agent: string, vendor: string) {
  return agent === vendor || agent === toolBaseName(vendor)
    ? isolate(agent)
    : `${isolate(agent)} (${isolate(vendor)})`;
}

function capitalize(value: string) {
  return value.charAt(0).toUpperCase() + value.slice(1);
}

/** Picks the ICU select branch and isolated arguments for a Knowledge channel. */
export function channelArguments(
  channel: ProvenanceChannel | undefined,
  options?: { capitalizeCustom?: boolean },
): ChannelArguments {
  const empty: ChannelArguments = {
    channel: "none",
    tool: "",
    device: "",
    agent: "",
    custom: "",
  };
  if (!channel) return empty;
  const fallback = (): ChannelArguments => {
    const words = channel.words.trim();
    if (!words) return empty;
    const custom = options?.capitalizeCustom ? capitalize(words) : words;
    return { ...empty, channel: "other", custom: isolate(custom) };
  };
  switch (channel.code) {
    case "web":
      return { ...empty, channel: "web" };
    case "step_up": {
      const tool = textValue(channel.values, "tool");
      return tool
        ? { ...empty, channel: "stepUpTool", tool: isolate(tool) }
        : { ...empty, channel: "stepUp" };
    }
    case "cli_sign_in": {
      const device = textValue(channel.values, "device");
      return device
        ? { ...empty, channel: "cliDevice", device: isolate(device) }
        : { ...empty, channel: "cli" };
    }
    case "chat_relay":
    case "cli_relay": {
      const agent = textValue(channel.values, "agent");
      const vendor = textValue(channel.values, "vendor");
      if (!agent || !vendor) return fallback();
      return {
        ...empty,
        channel: channel.code === "chat_relay" ? "chatRelay" : "cliRelay",
        agent: relayer(agent, vendor),
      };
    }
    default:
      return fallback();
  }
}
