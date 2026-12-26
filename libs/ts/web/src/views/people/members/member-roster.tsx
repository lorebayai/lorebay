"use client";

import { useFormats } from "@lorebay/ui/format";
import { useTranslations } from "#translator";
import { AgentFace } from "@lorebay/ui/at-work-now";
import { Avatar, AvatarFallback, AvatarImage } from "@lorebay/ui/avatar";
import { Card } from "@lorebay/ui/card";
import { Icon } from "@lorebay/ui/icon";
import { roleLabel } from "@lorebay/ui/role-picker";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import type { HostRole } from "../../../host";
import { filled } from "../../../slots";
import {
  followPeopleLink,
  initials,
  memberDate,
  memberRole,
  peopleHref,
  peopleText,
  type MemberRecord,
  type PeopleNavigation,
} from "./model";
import styles from "./members.module.css";

export function PersonFace({
  name,
  photo,
}: Pick<MemberRecord, "name" | "photo">) {
  return (
    <Avatar aria-hidden="true">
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
  if (!agents.length && remaining <= 0) return null;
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
  selectedUsername,
  phone,
  navigation,
  memberRowEnd,
}: {
  members: readonly MemberRecord[];
  namespace: string;
  roles: readonly HostRole[];
  viewerId: string;
  selectedUsername?: string;
  phone: boolean;
  navigation: PeopleNavigation;
  memberRowEnd?: Readonly<Record<string, ReactNode>>;
}) {
  const t = useTranslations();
  const format = useFormats();
  return (
    <Card className={styles.list}>
      <ul
        className={styles.rows}
        aria-label={t("web.people.memberRoster.members")}
        data-phone={phone || undefined}
      >
        {members.map((member) => {
          const href = peopleHref(
            "member",
            { namespace, username: member.username },
            navigation,
          );
          const selected = member.username === selectedUsername;
          const words = (
            <>
              <span className={styles.rowFace}>
                <PersonFace
                  name={peopleText(member.name)}
                  photo={member.photo}
                />
              </span>
              <span className={styles.rowWords}>
                <strong>
                  <bdi>{peopleText(member.name)}</bdi>
                  {member.id === viewerId && (
                    <small className={styles.you}>
                      {t("web.people.memberRoster.you")}
                    </small>
                  )}
                </strong>
                {member.removed_at && (
                  <span>
                    {t("web.people.memberRoster.formerDate", {
                      left: member.left ? "yes" : "no",
                      date: memberDate(member.removed_at, format),
                    })}
                  </span>
                )}
              </span>
              <span className={styles.roleMark}>
                {member.removed_at
                  ? t("web.people.memberRoster.formerMember")
                  : peopleText(roleLabel(roles, memberRole(member, roles)))}
              </span>
              {!phone && (
                <span className={styles.rowFigure}>
                  <AgentTiles member={member} />
                </span>
              )}
              {href && (
                <Icon icon={ChevronRight} className={styles.rowChevron} />
              )}
            </>
          );
          const end = memberRowEnd?.[member.id];
          return (
            <li
              key={member.id}
              className={filled(end) ? styles.withEnd : undefined}
            >
              {href ? (
                <a
                  className={styles.row}
                  href={href}
                  data-member={member.username}
                  aria-current={selected ? "page" : undefined}
                  onClick={(event) => {
                    followPeopleLink(event, href, navigation.onNavigate);
                  }}
                >
                  {words}
                </a>
              ) : (
                <span className={styles.row}>{words}</span>
              )}
              {end}
            </li>
          );
        })}
      </ul>
    </Card>
  );
}
