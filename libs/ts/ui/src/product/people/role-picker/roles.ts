export type MemberRoleOption = {
  id: string;
  label: string;
  description: string;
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

const agentCountFormat = new Intl.NumberFormat("en-US");

export function formatAgentCount(count: number) {
  return `${agentCountFormat.format(count)} ${count === 1 ? "agent" : "agents"}`;
}

export function formatMoreAgents(count: number) {
  return `${agentCountFormat.format(count)} more ${count === 1 ? "agent" : "agents"}`;
}

type RoleChangePreview = {
  option: MemberRoleOption;
  impact: RoleChangeImpact;
};

export function snapshotRoleChange(
  option: MemberRoleOption,
  impact: RoleChangeImpact,
): RoleChangePreview {
  // Callers can update their option or impact objects while a preview is open.
  return {
    option: { ...option },
    impact: { ...impact, agents: impact.agents.map((agent) => ({ ...agent })) },
  };
}

export function matchesRoleChange(
  preview: RoleChangePreview,
  roles: readonly MemberRoleOption[],
  impactFor: ((roleId: string) => RoleChangeImpact | undefined) | undefined,
): boolean {
  const role = roles.find(({ id }) => id === preview.option.id);
  if (
    !role ||
    role.label !== preview.option.label ||
    role.description !== preview.option.description
  )
    return false;

  const impact = impactFor?.(role.id);
  const previous = preview.impact;
  return (
    !!impact &&
    impact.passes === previous.passes &&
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
  );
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
  return name.trim().split(/\s+/u)[0] || name;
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
