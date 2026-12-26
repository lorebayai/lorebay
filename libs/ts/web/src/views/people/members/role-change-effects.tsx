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

function SpaceEffect({
  effect: { space, from, to, goals, requests, lines },
}: {
  effect: Extract<RoleChangeEffect, { kind: "space" }>;
}) {
  const t = useTranslations();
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
      {effectLines(t, lines)}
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
        {effectLines(t, lines)}
      </li>
    );
  });
  if (!groups.length && !change.hostLines.length)
    return t("web.people.roleChange.nothing");
  return (
    <ul className={styles.roleEffects} role="list">
      {groups}
      {change.hostLines.length > 0 && (
        <li>{effectLines(t, change.hostLines)}</li>
      )}
    </ul>
  );
}
