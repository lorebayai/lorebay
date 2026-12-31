import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { Translate } from "../../../../messages";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import {
  StateChip,
  type StateChipAppearance,
  type StateChipTone,
} from "../../../primitives/state-chip";
import { partClassName } from "../../../styles/part-class-name";
import { InlineOverflow } from "../../../styles/inline-overflow";
import { personFirstName, personInitials } from "../person-initials";
import styles from "./status-label.module.css";

type StatusContext = {
  name?: string;
  self: "yes" | "no";
  since?: string;
  count?: string;
};
type StatusDisplay = readonly [
  label:
    | Parameters<Translate>[0]
    | ((t: Translate, context: StatusContext) => string),
  presentation: StateChipTone | "face" | "word" | "failure-word",
  appearance?: StateChipAppearance,
];

function waiting(t: Translate, { name, self }: StatusContext) {
  return name
    ? t("ui.shared.statusLabel.waitingOn", { name, self })
    : t("ui.shared.statusLabel.waiting");
}

function blocked(t: Translate, { name, self }: StatusContext) {
  return name
    ? t("ui.shared.statusLabel.blockedBy", { name, self })
    : t("ui.shared.statusLabel.blocked");
}

function blockedAgent(t: Translate, { name, self }: StatusContext) {
  return name
    ? t("ui.shared.statusLabel.blockedBy", { name, self })
    : t("ui.shared.statusLabel.blockedByTask");
}

function quiet(t: Translate, { since }: StatusContext) {
  return since
    ? t("ui.shared.statusLabel.quietFor", { since })
    : t("ui.shared.statusLabel.quiet");
}

const statuses = {
  goal: {
    on: ["ui.shared.statusLabel.onTrack", "on"],
    risk: ["ui.shared.statusLabel.atRisk", "risk"],
    off: ["ui.shared.statusLabel.offTrack", "off"],
    missing: ["ui.shared.statusLabel.updateMissing", "neutral"],
    blocked: ["ui.shared.statusLabel.blocked", "risk"],
    proposed: ["ui.shared.statusLabel.proposed", "info"],
    achieved: ["ui.shared.statusLabel.achieved", "on"],
    dropped: ["ui.shared.statusLabel.dropped", "neutral"],
    new: ["ui.shared.statusLabel.new", "info"],
    repeating: ["ui.shared.statusLabel.repeating", "neutral"],
    "over-budget": ["ui.shared.statusLabel.overBudget", "risk"],
  },
  task: {
    planned: ["ui.shared.statusLabel.planned", "neutral"],
    working: ["ui.shared.statusLabel.working", "info"],
    waiting: [waiting, "face"],
    done: ["ui.shared.statusLabel.done", "on"],
    failed: ["ui.shared.statusLabel.failed", "off"],
    canceled: ["ui.shared.statusLabel.canceled", "neutral", "struck"],
    quiet: [quiet, "neutral"],
    blocked: [blocked, "neutral"],
  },
  agent: {
    "waiting-you": ["ui.shared.statusLabel.waitingOnYou", "word"],
    working: ["ui.shared.statusLabel.working", "word"],
    waiting: [waiting, "word"],
    blocked: [blockedAgent, "word"],
    failed: ["ui.shared.statusLabel.failed", "failure-word"],
    quiet: [quiet, "word"],
    idle: [
      (t, { since }) =>
        since
          ? t("ui.shared.statusLabel.idleFor", { since })
          : t("ui.shared.statusLabel.idle"),
      "word",
    ],
  },
  request: {
    waiting: [waiting, "face"],
    answered: ["ui.shared.statusLabel.answered", "on"],
    approved: ["ui.shared.statusLabel.approved", "on"],
    declined: ["ui.shared.statusLabel.declined", "neutral"],
    withdrawn: ["ui.shared.statusLabel.withdrawn", "neutral"],
    stale: ["ui.shared.statusLabel.stale", "neutral"],
    "taken-back": ["ui.shared.statusLabel.takenBack", "neutral"],
    handed: [
      (t, { name, self }) =>
        name
          ? t("ui.shared.statusLabel.handedTo", { name, self })
          : t("ui.shared.statusLabel.handed"),
      "face",
    ],
    "not-me": ["ui.shared.statusLabel.notMe", "neutral"],
  },
  file: {
    draft: ["ui.shared.statusLabel.draft", "neutral", "draft"],
    current: ["ui.shared.statusLabel.current", "on"],
    "cant-open": ["ui.shared.statusLabel.cantOpen", "off"],
  },
  review: {
    "to-review": ["ui.shared.statusLabel.toReview", "info"],
    accepted: ["ui.shared.statusLabel.accepted", "on"],
    returned: ["ui.shared.statusLabel.returned", "risk"],
    declined: ["ui.shared.statusLabel.declined", "neutral"],
    delivered: [
      (t, { name, self }) =>
        name
          ? t("ui.shared.statusLabel.deliveredTo", { name, self })
          : t("ui.shared.statusLabel.delivered"),
      "word",
    ],
  },
  verified: {
    checked: ["ui.shared.statusLabel.checked", "on"],
    "claimed-pass": ["ui.shared.statusLabel.claimedPass", "neutral"],
    failed: ["ui.shared.statusLabel.failed", "off"],
    "not-run": ["ui.shared.statusLabel.notRun", "neutral"],
  },
  knowledge: {
    "to-review": ["ui.shared.statusLabel.toReview", "info"],
    current: ["ui.shared.statusLabel.current", "on"],
    stale: ["ui.shared.statusLabel.stale", "neutral"],
    draft: ["ui.shared.statusLabel.draft", "neutral", "draft"],
    changed: ["ui.shared.statusLabel.changed", "info"],
    "new-waiting": ["ui.shared.statusLabel.newWaiting", "info"],
  },
  invitation: {
    pending: ["ui.shared.statusLabel.invited", "info"],
  },
  flag: {
    change: ["ui.shared.statusLabel.changeWaiting", "info"],
    broken: [
      (t, { count }) =>
        count
          ? t("ui.shared.statusLabel.brokenCount", {
              count,
              number: Number(count),
            })
          : t("ui.shared.statusLabel.linksBroken"),
      "risk",
    ],
    "review-passed": [
      (t, { since }) =>
        since
          ? t("ui.shared.statusLabel.reviewDatePassedOn", { since })
          : t("ui.shared.statusLabel.reviewDatePassed"),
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

export function resolveStatusLabel(
  t: Translate,
  {
    object,
    state,
    who,
    viewer,
    since,
    count,
  }: Pick<
    StatusLabelProps,
    "object" | "state" | "who" | "viewer" | "since" | "count"
  >,
) {
  const display = displays[object][state];
  if (!display) return null;

  const [template, presentation, appearance] = display;
  const recipient = who?.trim();
  const self = recipient && recipient === viewer ? "yes" : "no";
  const label =
    typeof template === "function"
      ? template(t, {
          name: recipient && personFirstName(recipient),
          self,
          since: since?.trim(),
          count: String(count ?? "").trim(),
        })
      : t(template);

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
  const t = useTranslations();
  const display = resolveStatusLabel(t, {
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
        <AvatarFallback>{personInitials(recipient, 1)}</AvatarFallback>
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
