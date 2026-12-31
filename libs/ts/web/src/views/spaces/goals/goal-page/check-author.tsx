import { personInitials } from "@lorebay/ui/person-initials";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Tile } from "@lorebay/ui/tile";
import type { GoalCheck } from "./goal-model";
import css from "../decision-shell/decision-shell.module.css";

export function CheckBadge({ check }: { check: GoalCheck }) {
  const badge = check.badge;
  if (!badge) return null;
  const tone =
    badge.tint === 1
      ? "tint-1"
      : badge.tint === 3
        ? "tint-3"
        : badge.tint === 2
          ? "tint-2"
          : undefined;
  const letter = personInitials(badge.name, 1);
  return check.by?.kind === "agent" ? (
    <Tile size="sm" letter={letter} tone={tone} />
  ) : (
    <Avatar size="sm" aria-hidden="true">
      <AvatarFallback>{letter}</AvatarFallback>
    </Avatar>
  );
}

export function CheckAuthor({ check }: { check: GoalCheck }) {
  if (!check.badge) return null;
  return (
    <span className={css.findingIcon}>
      <CheckBadge check={check} />
      {check.badge.name}
      {check.by?.kind === "agent" && check.by.harness && (
        <HarnessLogo
          {...check.by.harness}
          namedBy={check.badge.name}
          presentation="nested"
        />
      )}
    </span>
  );
}
