export type MemberRoleOption = {
  id: string;
  label: string;
  description: string;
  badge?: string;
};

export const coreRoles: readonly MemberRoleOption[] = [
  {
    id: "admin",
    label: "Admin",
    description: "Manages people and the org's settings",
  },
  { id: "member", label: "Member", description: "Works in spaces" },
];

export type RoleChangeImpact = {
  agents: readonly {
    name: string;
    harness?: string;
    tone?: "tint-1" | "tint-2" | "tint-3";
  }[];
  moreAgents?: number;
  passes: string;
};

export type RolePreviewImpact = RoleChangeImpact & {
  /** Stable identity of the work and recipients described in `passes`. */
  passesKey: string;
};

export type RoleImpactFor = (roleId: string) => RolePreviewImpact | undefined;

export type RoleChangePreview = {
  option: MemberRoleOption;
  impact: RolePreviewImpact;
};

export function snapshotRoleChange(
  option: MemberRoleOption,
  impact: RolePreviewImpact,
): RoleChangePreview {
  // Callers can update their option or impact objects while a preview is open.
  return {
    option: { ...option },
    impact: { ...impact, agents: impact.agents.map((agent) => ({ ...agent })) },
  };
}

export function currentRoleChange(
  preview: RoleChangePreview,
  roles: readonly MemberRoleOption[],
  impactFor: RoleImpactFor | undefined,
): RoleChangePreview | undefined {
  const option = roles.find(({ id }) => id === preview.option.id);
  if (!option) return undefined;

  const impact = impactFor?.(option.id);
  const previous = preview.impact;
  return typeof impact?.passesKey === "string" &&
    impact.passesKey.trim() &&
    impact.passesKey === previous.passesKey &&
    (impact.moreAgents ?? 0) === (previous.moreAgents ?? 0) &&
    impact.agents.length === previous.agents.length &&
    previous.agents.every((agent, index) => {
      const current = impact.agents[index];
      return (
        current?.name === agent.name &&
        current.harness === agent.harness &&
        current.tone === agent.tone
      );
    })
    ? { option, impact }
    : undefined;
}

export type RolePickerPerson = {
  /** Stable identity for tying confirmation to the member who opened it. */
  id: string;
  name: string;
  organization: string;
  current: string;
  self?: boolean;
};

export function roleLabel(
  roles: readonly MemberRoleOption[],
  id: string,
): string {
  return roles.find((option) => option.id === id)?.label ?? id;
}

export function firstName(name: string) {
  const trimmed = name.trim();
  return /^[\p{Script=Latin}\p{M}\s.’'-]+$/u.test(trimmed)
    ? (trimmed.split(/\s+/u)[0] ?? trimmed)
    : trimmed;
}

export function roleWithArticle(role: MemberRoleOption) {
  const name = role.label.toLowerCase();
  return `${/^[aeiou]/u.test(name) ? "an" : "a"} ${name}`;
}

export function roleChangeMessage(
  person: Pick<RolePickerPerson, "name" | "self">,
  role: MemberRoleOption,
) {
  return `${person.self ? "You're" : `${firstName(person.name)} is`} ${roleWithArticle(role)} now`;
}
