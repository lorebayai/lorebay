import type { Translate } from "@lorebay/ui/messages";
import { useTranslations } from "#translator";
import type { RoleChange, RoleChangeEffect } from "../../../host";
import { spaceRoleName } from "../../spaces/spaces/members/members-model";
import { peopleText } from "./model";
import styles from "./members.module.css";

function effectLines(t: Translate, lines: readonly string[]) {
  return lines.map((line, index) => (
    <div key={`${String(index)}:${line}`}>{peopleText(t, line)}</div>
  ));
}

function handoffLines(t: Translate, effect: RoleChangeEffect) {
  const goals = effect.kind === "space" ? effect.goals.length : effect.goals;
  const { requests, lines } = effect;
  if (!goals && !requests) return effectLines(t, lines);

  // The host sends its English count summary beside the structured handoffs.
  const counts = [
    goals > 0 && `${String(goals)} ${goals === 1 ? "goal" : "goals"}`,
    requests > 0 &&
      `${String(requests)} ${requests === 1 ? "request" : "requests"}`,
  ].filter(Boolean);
  const place =
    effect.kind === "private_spaces"
      ? ` in ${String(effect.spaces)} ${effect.spaces === 1 ? "private space" : "private spaces"}`
      : "";
  const summary = `${counts.join(" and ")}${place} ${goals + requests === 1 ? "passes" : "pass"} on.`;
  return effectLines(
    t,
    lines.filter((line) => line !== summary),
  );
}

function SpaceEffect({
  effect,
}: {
  effect: Extract<RoleChangeEffect, { kind: "space" }>;
}) {
  const t = useTranslations();
  const { space, from, to, goals, requests } = effect;
  const name = peopleText(t, space.name);
  return (
    <li>
      <div className={styles.roleEffectHeading}>
        <bdi>{name}</bdi>
        {" · "}
        <bdi dir="ltr">
          <bdi>{peopleText(t, spaceRoleName(t, from))}</bdi>
          {" → "}
          <bdi>{peopleText(t, spaceRoleName(t, to))}</bdi>
        </bdi>
      </div>
      {goals.map(({ id, key }) => (
        <div key={id}>
          {t.rich("web.people.roleChange.passes", {
            key: peopleText(t, key),
            space: name,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </div>
      ))}
      {requests > 0 && (
        <div>
          {t("web.people.roleChange.openRequests", { count: requests })}
        </div>
      )}
      {handoffLines(t, effect)}
    </li>
  );
}

export function RoleChangeEffects({
  change,
  part = "all",
}: {
  change: RoleChange;
  part?: "all" | "spaces" | "host";
}) {
  const t = useTranslations();
  const groups =
    part === "host"
      ? []
      : change.preview.flatMap((effect) => {
          if (effect.kind === "space") {
            return <SpaceEffect key={effect.space.id} effect={effect} />;
          }

          const { goals, requests, spaces, lines } = effect;
          if (
            goals === 0 &&
            requests === 0 &&
            spaces === 0 &&
            lines.length === 0
          )
            return [];
          return (
            <li key="private_spaces">
              {goals > 0 && requests > 0 ? (
                <div>
                  {t("web.people.roleChange.privateGoalsAndRequests", {
                    goals,
                    requests,
                    spaces,
                  })}
                </div>
              ) : goals > 0 ? (
                <div>
                  {t("web.people.roleChange.privateGoals", { goals, spaces })}
                </div>
              ) : requests > 0 ? (
                <div>
                  {t("web.people.roleChange.privateRequests", {
                    requests,
                    spaces,
                  })}
                </div>
              ) : spaces > 0 ? (
                <div className={styles.roleEffectHeading}>
                  {t("web.people.roleChange.privateSpaces", { spaces })}
                </div>
              ) : null}
              {handoffLines(t, effect)}
            </li>
          );
        });
  const hostLines = part === "spaces" ? [] : change.hostLines;
  if (!groups.length && !hostLines.length)
    return t("web.people.roleChange.nothing");
  return (
    <ul className={styles.roleEffects} role="list">
      {groups}
      {hostLines.length > 0 && <li>{effectLines(t, hostLines)}</li>}
    </ul>
  );
}
