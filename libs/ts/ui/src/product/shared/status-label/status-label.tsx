import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import {
  StateChip,
  type StateChipAppearance,
  type StateChipTone,
} from "../../../primitives/state-chip";
import { partClassName } from "../../../styles/part-class-name";
import { InlineOverflow } from "../../../styles/inline-overflow";
import styles from "./status-label.module.css";

type StatusContext = { name?: string; since?: string; count?: string };
type StatusDisplay = readonly [
  label: string | ((context: StatusContext) => string),
  presentation: StateChipTone | "face" | "word" | "failure-word",
  appearance?: StateChipAppearance,
];

function waiting({ name }: StatusContext) {
  return name ? `Waiting on ${name}` : "Waiting";
}

function blocked({ name }: StatusContext) {
  return name ? `Blocked by ${name}` : "Blocked";
}

function quiet({ since }: StatusContext) {
  return since ? `Quiet for ${since}` : "Quiet";
}

const statuses = {
  goal: {
    on: ["On track", "on"],
    risk: ["At risk", "risk"],
    off: ["Off track", "off"],
    missing: ["Update missing", "neutral"],
    blocked: ["Blocked", "risk"],
    proposed: ["Proposed", "info"],
    achieved: ["Achieved", "on"],
    dropped: ["Dropped", "neutral"],
    new: ["New", "info"],
    repeating: ["Repeating", "neutral"],
    "over-budget": ["Over budget", "risk"],
  },
  task: {
    planned: ["Planned", "neutral"],
    working: ["Working", "info"],
    waiting: [waiting, "face"],
    done: ["Done", "on"],
    failed: ["Failed", "off"],
    canceled: ["Canceled", "neutral", "struck"],
    quiet: [quiet, "neutral"],
    blocked: [blocked, "neutral"],
  },
  agent: {
    "waiting-you": ["Waiting on you", "word"],
    working: ["Working", "word"],
    waiting: [waiting, "word"],
    blocked: [blocked, "word"],
    failed: ["Failed", "failure-word"],
    quiet: [quiet, "word"],
    idle: [({ since }) => (since ? `Idle ${since}` : "Idle"), "word"],
  },
  request: {
    waiting: [waiting, "face"],
    answered: ["Answered", "on"],
    approved: ["Approved", "on"],
    declined: ["Declined", "neutral"],
    withdrawn: ["Withdrawn", "neutral"],
    stale: ["Stale", "neutral"],
    "taken-back": ["Taken back", "neutral"],
    handed: [({ name }) => (name ? `Handed to ${name}` : "Handed"), "face"],
    "not-me": ["Not me", "neutral"],
  },
  file: {
    draft: ["Draft", "neutral", "draft"],
    current: ["Current", "on"],
    "cant-open": ["Can't open", "off"],
  },
  review: {
    "to-review": ["To review", "info"],
    accepted: ["Accepted", "on"],
    returned: ["Returned", "risk"],
    declined: ["Declined", "neutral"],
    delivered: [
      ({ name }) => (name ? `Delivered to ${name}` : "Delivered"),
      "word",
    ],
  },
  verified: {
    checked: ["Checked", "on"],
    "claimed-pass": ["Claimed pass", "neutral"],
    failed: ["Failed", "off"],
    "not-run": ["Not run", "neutral"],
  },
  knowledge: {
    "to-review": ["To review", "info"],
    current: ["Current", "on"],
    stale: ["Stale", "neutral"],
    draft: ["Draft", "neutral", "draft"],
    changed: ["Changed since you looked", "info"],
    "new-waiting": ["New, waiting", "info"],
  },
  invitation: {
    pending: ["Invited", "info"],
  },
  flag: {
    change: ["Change waiting", "info"],
    broken: [
      ({ count }) => {
        if (!count) return "Links broken";
        return count === "1" ? "1 link broken" : `${count} links broken`;
      },
      "risk",
    ],
    "review-passed": [
      ({ since }) =>
        since ? `Review date passed · ${since}` : "Review date passed",
      "neutral",
    ],
  },
} satisfies Record<string, Record<string, StatusDisplay>>;

export type StatusObject = keyof typeof statuses;
export type StatusState<Object extends StatusObject> =
  keyof (typeof statuses)[Object];

type ObjectState = {
  [Object in StatusObject]: { object: Object; state: StatusState<Object> };
}[StatusObject];

export type StatusLabelValue = ObjectState & {
  who?: string;
  viewer?: string;
  since?: string;
  count?: number | string;
};

export type StatusLabelProps = Omit<PartProps<"span">, "children"> &
  StatusLabelValue;

const displays: Record<StatusObject, Record<string, StatusDisplay>> = statuses;

export function resolveStatusLabel({
  object,
  state,
  who,
  viewer,
  since,
  count,
}: Pick<
  StatusLabelProps,
  "object" | "state" | "who" | "viewer" | "since" | "count"
>) {
  const display = displays[object][state];
  if (!display) return null;

  const [template, presentation, appearance] = display;
  const recipient = who?.trim();
  const name =
    recipient && recipient === viewer ? "you" : recipient?.split(/\s+/u)[0];
  const label =
    typeof template === "function"
      ? template({
          name,
          since: since?.trim(),
          count: String(count ?? "").trim(),
        })
      : template;

  return { label, presentation, appearance, recipient };
}

export function StatusLabel({
  object,
  state,
  who,
  viewer,
  since,
  count,
  render,
  className,
  ...props
}: StatusLabelProps) {
  const display = resolveStatusLabel({
    object,
    state,
    who,
    viewer,
    since,
    count,
  });
  if (!display) return null;

  const { label, presentation, appearance, recipient } = display;
  if (presentation === "word" || presentation === "failure-word") {
    const own = {
      className: partClassName(styles.word, className),
      "data-variant": presentation,
      children: (
        <InlineOverflow
          as="span"
          className={styles.wordLabel}
          scrollFromControl
        >
          {label}
        </InlineOverflow>
      ),
    };
    return renderElement("span", mergeProps(own, props), render);
  }

  const leading =
    presentation === "face" && recipient ? (
      <Avatar aria-hidden="true" className={styles.avatar}>
        <AvatarFallback>{Array.from(recipient)[0]}</AvatarFallback>
      </Avatar>
    ) : undefined;
  return (
    <StateChip
      {...props}
      render={render}
      className={className}
      tone={presentation === "face" ? "neutral" : presentation}
      appearance={appearance}
      leading={leading}
    >
      {label}
    </StateChip>
  );
}
