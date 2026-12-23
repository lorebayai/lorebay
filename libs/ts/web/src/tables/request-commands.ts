const commandByOperation: ReadonlyMap<
  string,
  readonly [decision: string, parts?: string]
> = new Map([
  ["accept_goal", ["accept"]],
  ["accept_task", ["accept"]],
  ["ack_goal", ["ack", "--by <time>"]],
  ["ack_request", ["ack", "--by <time>"]],
  ["answer_goal", ["answer", "<answer>"]],
  ["answer_request", ["answer", "<answer>"]],
  ["approve_goal", ["approve"]],
  ["approve_knowledge", ["approve"]],
  ["approve_request", ["approve"]],
  ["confirm_goal", ["confirm"]],
  ["decline_goal", ["decline"]],
  ["decline_knowledge", ["decline"]],
  ["decline_request", ["decline"]],
  ["decline_task", ["decline", "--reason <reason>"]],
  ["dismiss_knowledge", ["dismiss"]],
  ["hand_off_request", ["hand-off", "--to <person> --reason <text>"]],
  ["not_me_knowledge", ["not-me"]],
  ["not_me_request", ["not-me"]],
  ["not_yet_goal", ["not-yet", "--reason <text>"]],
  ["reassign_request", ["reassign", "--to <person> --reason <text>"]],
  ["return_task", ["return", "--reason <text>"]],
]);

const coreActions: ReadonlyMap<string, DecisionAction> = new Map([
  ["result", "review"],
  ["achievement", "decide"],
  ["ownership", "decide"],
]);

const namedDecisions: ReadonlyMap<
  string,
  readonly (readonly [decision: string, action: string])[]
> = new Map([
  ["question", [["answer", "answer"]]],
  [
    "approval",
    [
      ["approve", "approve"],
      ["decline", "decline"],
    ],
  ],
  [
    "blocked_goal",
    [
      ["answer", "answer"],
      ["ack", "acknowledge"],
    ],
  ],
]);

const readBeforeDeciding: ReadonlySet<string> = new Set([
  "proposal",
  "result",
  "achievement",
]);

/** A core decision the notice has a sentence for. */
export type DecisionAction =
  | "answer"
  | "approve"
  | "decline"
  | "approve_or_decline"
  | "acknowledge"
  | "answer_or_acknowledge"
  | "review"
  | "decide";

/** `verb` is a plugin kind's own word, set only when no core `action` fits. */
type DecisionNotice = {
  action?: DecisionAction;
  verb?: string;
  commands: readonly string[];
};

/** Quotes one CLI argument for a POSIX-compatible shell. */
export function quoteCliArgument(value: string): string {
  return /^[A-Za-z0-9_][A-Za-z0-9_./:-]*$/u.test(value)
    ? value
    : "'" + value.replaceAll("'", "'\\''") + "'";
}

/** Projects authorized decisions in their given order as documented CLI forms, after the show command of a kind read before it's decided. */
export function requestCommands(
  request: {
    kind: string;
    verb?: string;
    target: { kind: string } | null;
    decisions: readonly string[];
  },
  reference: string,
  space?: string,
): DecisionNotice | undefined {
  const commands: string[] = [];
  const offered = new Set<string>();
  for (const operation of request.decisions) {
    const command = commandByOperation.get(operation);
    if (!command) continue;
    const [decision, parts] = command;
    const group = operation === "dismiss_knowledge" ? "knowledge" : "request";
    const call = [`lorebay ${group} ${decision}`, quoteCliArgument(reference)];
    if (parts) call.push(parts);
    if (space) call.push("--space", quoteCliArgument(space));
    commands.push(call.join(" "));
    offered.add(decision);
  }
  if (!commands.length) return undefined;

  if (readBeforeDeciding.has(request.kind)) {
    const show = ["lorebay request show", quoteCliArgument(reference)];
    if (space) show.push("--space", quoteCliArgument(space));
    commands.unshift(show.join(" "));
  }

  const named = namedDecisions
    .get(request.kind)
    ?.filter(([decision]) => offered.has(decision))
    .map(([, action]) => action)
    .join("_or_") as DecisionAction | "" | undefined;
  const action =
    named ||
    (request.kind === "proposal"
      ? request.target?.kind === "goal"
        ? "decide"
        : "review"
      : coreActions.get(request.kind));
  const verb =
    !action && /^[^.]+\..+$/u.test(request.kind) ? request.verb : undefined;
  return { action, verb, commands };
}
