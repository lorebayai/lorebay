"use client";

import { useFormats } from "@lorebay/ui/format";
import { useTranslations } from "#translator";
import { AgentFace } from "@lorebay/ui/at-work-now";
import { Avatar, AvatarFallback, AvatarImage } from "@lorebay/ui/avatar";
import { roleLabel } from "@lorebay/ui/role-picker";
import { Tile } from "@lorebay/ui/tile";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Bot } from "lucide-react";
import {
  SpaceMemberRow,
  SpaceMemberRowGroup,
} from "@lorebay/ui/space-member-row";
import type { MemberDisplayColumn } from "../../../slots";
import type { ReactNode } from "react";
import type { HostRole } from "../../../host";
import {
  followPeopleLink,
  initials,
  memberDate,
  memberRole,
  memberHref,
  peopleText,
  type MemberRecord,
  type PeopleNavigation,
} from "./model";
import styles from "./members.module.css";

export function PersonFace({
  name,
  photo,
  size,
  pale,
}: Pick<MemberRecord, "name" | "photo"> & { size?: "lg"; pale?: boolean }) {
  return (
    <Avatar aria-hidden="true" size={size} variant={pale ? "pale" : undefined}>
      {photo && <AvatarImage src={photo} alt="" />}
      <AvatarFallback>{initials(name)}</AvatarFallback>
    </Avatar>
  );
}

function AgentTiles({ member }: { member: MemberRecord }) {
  const agents = member.sponsoredAgents.slice(0, 3);
  const t = useTranslations();
  const format = useFormats();
  const remaining = member.agents - agents.length;
  if (member.removed_at) return null;
  if (!agents.length && remaining <= 0) return null;
  if (!agents.length)
    return (
      <span className={styles.agentTiles}>
        <Tile icon={Bot} size="sm" />
        <span className={styles.agentOverflow}>
          {t("web.people.memberRoster.agentCount", { count: remaining })}
        </span>
      </span>
    );
  return (
    <span className={styles.agentTiles}>
      <VisuallyHidden>
        {t("web.people.memberRoster.agentCount", { count: member.agents })}
      </VisuallyHidden>
      {agents.map((agent) => (
        <AgentFace agent={agent} size="compact" key={agent.id} />
      ))}
      {remaining > 0 && (
        <span className={styles.agentOverflow} aria-hidden="true">
          +{format.number(remaining)}
        </span>
      )}
    </span>
  );
}

export function MemberRoster({
  members,
  namespace,
  roles,
  viewerId,
  selectedMemberId,
  selectedUsername,
  phone,
  navigation,
  memberRowEnd,
  work,
  columns,
}: {
  members: readonly MemberRecord[];
  namespace: string;
  roles: readonly HostRole[];
  viewerId: string;
  selectedMemberId?: string;
  selectedUsername?: string;
  phone: boolean;
  navigation: PeopleNavigation;
  memberRowEnd?: Readonly<Record<string, ReactNode>>;
  work: boolean;
  columns: readonly MemberDisplayColumn[];
}) {
  const t = useTranslations();
  const format = useFormats();
  function row(member: MemberRecord) {
    const href = memberHref(namespace, member, navigation);
    const selected =
      selectedMemberId !== undefined
        ? member.id === selectedMemberId
        : member.username === selectedUsername;
    const name = peopleText(t, member.name);
    return (
      <SpaceMemberRow
        key={member.id}
        listItem
        phone={phone}
        href={href}
        onNavigate={
          href
            ? (event) => {
                followPeopleLink(event, href, navigation.onNavigate);
              }
            : undefined
        }
        data-member={member.username}
        data-member-id={member.id}
        selected={selected}
        mark={
          <PersonFace
            name={name}
            photo={member.photo}
            pale={Boolean(member.removed_at)}
          />
        }
        name={name}
        you={member.id === viewerId}
        former={Boolean(member.removed_at)}
        end={
          member.removed_at
            ? t("web.people.memberRoster.formerDate", {
                left: member.left ? "yes" : "no",
                date: memberDate(member.removed_at, format),
              })
            : peopleText(t, roleLabel(roles, memberRole(member, roles)))
        }
        columns={[
          ...columns.map(({ id, values }) => ({
            id,
            content: values[member.id] && <bdi>{values[member.id]}</bdi>,
          })),
          ...(work
            ? [{ id: "work", content: <AgentTiles member={member} /> }]
            : []),
        ]}
        accessory={memberRowEnd?.[member.id]}
      />
    );
  }
  const former = members.filter(({ removed_at }) => removed_at);
  const current = members.filter(({ removed_at }) => !removed_at);
  const formerLabel = t("web.people.memberRoster.formerMembers");
  return (
    <>
      {current.length > 0 && (
        <SpaceMemberRowGroup
          listLabel={t("web.people.memberRoster.members")}
          phone={phone}
        >
          {current.map(row)}
        </SpaceMemberRowGroup>
      )}
      {former.length > 0 && (
        <section className={styles.formerGroup}>
          <h2>{formerLabel}</h2>
          <SpaceMemberRowGroup listLabel={formerLabel} phone={phone}>
            {former.map(row)}
          </SpaceMemberRowGroup>
        </section>
      )}
    </>
  );
}
