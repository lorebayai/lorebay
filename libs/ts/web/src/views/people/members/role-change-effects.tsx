import type { RoleChange, RoleChangeEffect } from "../../../host";
import { roles as spaceRoles } from "../../spaces/spaces/members/members-model";
import { counted, peopleText } from "./model";
import styles from "./members.module.css";

function roleLabel(role: string) {
  return spaceRoles.find((label) => label.toLowerCase() === role) ?? role;
}

function effectLines(lines: readonly string[]) {
  return lines.map((line, index) => (
    <div key={`${String(index)}:${line}`}>{peopleText(line)}</div>
  ));
}

function SpaceEffect({
  effect: { space, from, to, goals, requests, lines },
}: {
  effect: Extract<RoleChangeEffect, { kind: "space" }>;
}) {
  const name = peopleText(space.name);
  return (
    <li>
      <div className={styles.roleEffectHeading}>
        <bdi>{name}</bdi>
        {" · "}
        <bdi dir="ltr">
          <bdi>{peopleText(roleLabel(from))}</bdi>
          {" → "}
          <bdi>{peopleText(roleLabel(to))}</bdi>
        </bdi>
      </div>
      {goals.map(({ id, key }) => (
        <div key={id}>
          <bdi>{peopleText(key)}</bdi>
          {" · passes to "}
          <bdi>{name}</bdi>’s Owner
        </div>
      ))}
      {requests > 0 && (
        <div>
          {peopleText(
            `${counted(requests, "open request")} ${requests === 1 ? "passes" : "pass"} on`,
          )}
        </div>
      )}
      {effectLines(lines)}
    </li>
  );
}

export function RoleChangeEffects({ change }: { change: RoleChange }) {
  const groups = change.preview.flatMap((effect) => {
    if (effect.kind === "space")
      return <SpaceEffect key={effect.space.id} effect={effect} />;

    const { goals, requests, spaces, lines } = effect;
    if (goals === 0 && requests === 0 && lines.length === 0) return [];
    const scope = counted(spaces, "private space");
    const recipient =
      spaces === 1 ? "Its space’s Owner" : "Their spaces’ Owners";
    return (
      <li key="private_spaces">
        {goals > 0 && (
          <div>
            {peopleText(`${counted(goals, "goal")} in ${scope} · ${recipient}`)}
          </div>
        )}
        {requests > 0 && (
          <div>
            {peopleText(
              `${counted(requests, "request")} in ${scope} · ${recipient}`,
            )}
          </div>
        )}
        {effectLines(lines)}
      </li>
    );
  });
  if (!groups.length && !change.hostLines.length) return "Nothing";
  return (
    <ul className={styles.roleEffects} role="list">
      {groups}
      {change.hostLines.length > 0 && <li>{effectLines(change.hostLines)}</li>}
    </ul>
  );
}
