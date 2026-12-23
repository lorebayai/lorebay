import { useTranslations } from "#translator";
import type { RoleChange, RoleChangeEffect } from "../../../host";
import { roles as spaceRoles } from "../../spaces/spaces/members/members-model";
import { peopleText } from "./model";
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
  const t = useTranslations();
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
          {t.rich("web.people.roleChange.passes", {
            key: peopleText(key),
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
      {effectLines(lines)}
    </li>
  );
}

export function RoleChangeEffects({ change }: { change: RoleChange }) {
  const t = useTranslations();
  const groups = change.preview.flatMap((effect) => {
    if (effect.kind === "space")
      return <SpaceEffect key={effect.space.id} effect={effect} />;

    const { goals, requests, spaces, lines } = effect;
    if (goals === 0 && requests === 0 && lines.length === 0) return [];
    return (
      <li key="private_spaces">
        {goals > 0 && (
          <div>
            {t("web.people.roleChange.privateGoals", { goals, spaces })}
          </div>
        )}
        {requests > 0 && (
          <div>
            {t("web.people.roleChange.privateRequests", { requests, spaces })}
          </div>
        )}
        {effectLines(lines)}
      </li>
    );
  });
  if (!groups.length && !change.hostLines.length)
    return t("web.people.roleChange.nothing");
  return (
    <ul className={styles.roleEffects} role="list">
      {groups}
      {change.hostLines.length > 0 && <li>{effectLines(change.hostLines)}</li>}
    </ul>
  );
}
