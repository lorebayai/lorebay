"use client";

import { useTranslations } from "#translator";
import { ChevronRight, Inbox, Search, Users } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { matchesFoldedText } from "../../../format/search-text";
import { Icon } from "../../../icon";
import { Card } from "../../../primitives/card";
import { Input } from "../../../primitives/input";
import { Link } from "../../../primitives/link";
import { createToaster, ToastRegion } from "../../../primitives/toast";
import { Tray, TrayHeader } from "../../../primitives/tray";
import {
  RoleImpactDialog,
  roleLabel,
  type MemberRoleOption,
  type RoleChangeImpact,
} from "../role-picker";
import { currentRoleChange, snapshotRoleChange } from "../role-picker/roles";
import { MemberDetailsSheet, RemovalDialog } from "./member-dialogs";
import { MemberRow } from "./member-row";
import {
  mayManage,
  memberPerson,
  resolveMember,
  type Member,
  type MemberRemoval,
  type MemberRemovalImpact,
  type MemberRosterProps,
  type MemberTarget,
} from "./member-types";
import styles from "./member-row.module.css";

type MemberIntent = { kind: MemberRemoval } | { kind: "role"; role: string };
type PhoneSelection = { member: Member; closing?: true; intent?: MemberIntent };
type Confirmation = {
  member: Member;
  closing?: true;
} & (
  | { kind: MemberRemoval }
  | { kind: "role"; option: MemberRoleOption; impact: RoleChangeImpact }
);
type RemovalPreview = {
  member: Member;
  organization: string;
  kind: MemberRemoval;
};

const columns = {
  person: "ui.people.memberRoster.personColumn",
  role: "ui.people.memberRoster.roleColumn",
  agents: "ui.people.memberRoster.agentsColumn",
  joined: "ui.people.memberRoster.joinedColumn",
  actions: "ui.people.memberRoster.actionsColumn",
} as const;

function matchesRemovalImpact(
  previous: MemberRemovalImpact,
  current: MemberRemovalImpact,
  kind: MemberRemoval,
) {
  return (
    (kind === "leave" || current.possessive === previous.possessive) &&
    current.passes === previous.passes &&
    (current.moreAgents ?? 0) === (previous.moreAgents ?? 0) &&
    current.agents.length === previous.agents.length &&
    previous.agents.every((agent, index) => {
      const next = current.agents[index];
      return (
        next?.name === agent.name &&
        next.harness === agent.harness &&
        next.tone === agent.tone &&
        next.stops === agent.stops
      );
    })
  );
}

function allows(
  props: MemberRosterProps,
  member: Member,
  intent: MemberIntent,
) {
  const self = member.id === props.viewerId;
  if (intent.kind !== "role") {
    return (
      !!props.onRemove &&
      (intent.kind === "leave"
        ? self && !member.roleLock
        : !self && mayManage(props, member))
    );
  }
  return (
    intent.role !== member.role &&
    mayManage(props, member) &&
    !!props.onRoleChange
  );
}

function confirmationIntent(confirmation: Confirmation): MemberIntent {
  return confirmation.kind === "role"
    ? { kind: "role", role: confirmation.option.id }
    : { kind: confirmation.kind };
}

export function MemberRoster(props: MemberRosterProps) {
  return (
    <Roster
      key={`${encodeURIComponent(props.organizationId)}:${props.viewerId}:${props.variant ?? "table"}`}
      {...props}
    />
  );
}

function Roster(props: MemberRosterProps) {
  const t = useTranslations();
  const {
    organization,
    members,
    total,
    variant = "table",
    initialSearch = "",
    settingsHref,
    allMembersHref,
    phoneLinks,
    roles,
    header,
    rowEnd,
    footer,
    impactFor,
  } = props;
  const table = variant === "table";
  const phone = variant === "phone";
  const headingId = useId();
  const [search, setSearch] = useState(initialSearch);
  const [selection, setSelection] = useState<PhoneSelection | null>(null);
  const [confirmation, setConfirmation] = useState<Confirmation | null>(null);
  const [toaster] = useState(() => createToaster());
  const searchInput = useRef<HTMLInputElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const latest = useRef<MemberRosterProps | null>(null);
  const pendingRemoval = useRef<RemovalPreview | null>(null);
  const confirmationUsed = useRef<Confirmation | null>(null);
  const retiringRows = useRef(new Set<string>());

  useLayoutEffect(() => {
    latest.current = props;
    return () => {
      latest.current = null;
    };
  }, [props]);

  const shown = table
    ? members.filter(
        ({ name, email }) =>
          matchesFoldedText(name, search) ||
          (email !== undefined && matchesFoldedText(email, search)),
      )
    : members.slice(0, 4);

  function rowElement(id: string) {
    return root.current?.querySelector<HTMLElement>(
      `[data-member-id="${CSS.escape(id)}"]`,
    );
  }

  function focusMember(id: string, action: "sheet" | "more" | "primary") {
    const selector =
      action === "primary"
        ? 'button[aria-haspopup="menu"]'
        : `[data-member-action="${action}"]`;
    return (
      rowElement(id)?.querySelector<HTMLElement>(selector) ?? heading.current
    );
  }

  function isAllowed(target: MemberTarget, intent: MemberIntent) {
    const current = latest.current;
    const member = current && resolveMember(current, target);
    return current && member && allows(current, member, intent)
      ? current
      : null;
  }

  function changeRole(member: MemberTarget, role: string) {
    isAllowed(member, { kind: "role", role })?.onRoleChange?.(member.id, role);
  }

  function openConfirmation(next: Confirmation) {
    if (!isAllowed(next.member, confirmationIntent(next))) return;
    confirmationUsed.current = null;
    setConfirmation({ ...next, member: { ...next.member } });
  }

  function closeConfirmation() {
    setConfirmation((current) => current && { ...current, closing: true });
  }

  function approvedRemoval({ member, organization, kind }: RemovalPreview) {
    const current = latest.current;
    const live = current && resolveMember(current, member);
    if (
      current &&
      live &&
      current.organization === organization &&
      (kind === "leave" || live.name === member.name) &&
      allows(current, live, { kind }) &&
      matchesRemovalImpact(member.impact, live.impact, kind)
    )
      return current.onRemove;
    return undefined;
  }

  async function finishRemoval(preview: RemovalPreview) {
    const { member, kind } = preview;
    if (!approvedRemoval(preview) || retiringRows.current.has(member.id))
      return;
    const row = rowElement(member.id);
    const previousIndex = shown.findIndex(({ id }) => id === member.id);
    const next = shown[previousIndex + 1] ?? shown[previousIndex - 1];
    const nextFocus = next
      ? focusMember(next.id, phone ? "sheet" : "primary")
      : heading.current;
    nextFocus?.focus({ preventScroll: true });
    if (row) {
      retiringRows.current.add(member.id);
      row.inert = true;
      try {
        // Let the fade and collapse finish together before committing the removal.
        row.style.setProperty(
          "--member-row-retiring-height",
          `${String(row.getBoundingClientRect().height)}px`,
        );
        row.dataset.removing = "";
        await Promise.all(
          row.getAnimations().map((animation) => animation.finished),
        );
      } catch {
        // A canceled animation still needs the current permission and effects.
      } finally {
        row.inert = false;
        delete row.dataset.removing;
        row.style.removeProperty("--member-row-retiring-height");
        retiringRows.current.delete(member.id);
      }
    }
    approvedRemoval(preview)?.(member.id, kind);
  }

  function finishConfirmation() {
    const confirmed = pendingRemoval.current;
    pendingRemoval.current = null;
    setConfirmation(null);
    if (!confirmation) return;
    const { member } = confirmation;
    focusMember(member.id, phone ? "sheet" : "more")?.focus({
      preventScroll: true,
    });
    if (confirmed) void finishRemoval(confirmed);
  }

  function confirm() {
    if (
      !confirmation ||
      confirmation.closing ||
      confirmationUsed.current === confirmation
    )
      return;
    const { member, kind } = confirmation;
    const current = isAllowed(member, confirmationIntent(confirmation));
    if (!current) return;
    if (kind === "role") {
      const roleChange = currentRoleChange(
        confirmation,
        current.roles,
        current.impactFor,
      );
      if (!roleChange) return;
      confirmationUsed.current = confirmation;
      current.onRoleChange?.(member.id, roleChange.option.id);
    } else if (removalPreview && approvedRemoval(removalPreview)) {
      confirmationUsed.current = confirmation;
      pendingRemoval.current = removalPreview;
    }
  }

  function closeSelection(intent?: MemberIntent) {
    setSelection((current) =>
      current && !current.closing
        ? { ...current, closing: true, intent }
        : current,
    );
  }

  function selectInSheet(intent: MemberIntent) {
    if (selection && !selection.closing && isAllowed(selection.member, intent))
      closeSelection(intent);
  }

  function finishSelection() {
    setSelection(null);
    if (!selection?.intent) return;
    const { member, intent } = selection;
    focusMember(member.id, "sheet")?.focus({ preventScroll: true });
    if (intent.kind !== "role") {
      openConfirmation({ member, kind: intent.kind });
      return;
    }
    const current = isAllowed(member, intent);
    const option = current?.roles.find(({ id }) => id === intent.role);
    if (!option) return;
    const impact = current?.impactFor?.(option.id);
    if (impact)
      openConfirmation({
        member,
        kind: "role",
        ...snapshotRoleChange(option, impact),
      });
    else changeRole(member, option.id);
  }

  async function copyEmail(member: Member) {
    const current = latest.current;
    const live = current && resolveMember(current, member);
    if (
      !current ||
      !live ||
      !live.email ||
      live.email !== member.email ||
      (live.id !== current.viewerId && !mayManage(current, live))
    )
      return;
    try {
      await navigator.clipboard.writeText(live.email);
      if (latest.current)
        toaster.success(
          t("ui.people.memberRoster.copied", {
            email: `\u2068${live.email}\u2069`,
          }),
        );
    } catch {
      if (latest.current) toaster.error(t("ui.people.memberRoster.copyFailed"));
    }
  }

  const rows = shown.map((member) => {
    const person = memberPerson(props, member);
    const canRemove = allows(props, member, {
      kind: person.self ? "leave" : "remove",
    });
    const canEdit = mayManage(props, member);
    return (
      <MemberRow
        key={member.id}
        variant={variant}
        member={member}
        organization={organization}
        self={person.self}
        canManage={props.canManage}
        roles={roles}
        impactFor={impactFor}
        end={rowEnd?.(member)}
        onRoleChange={
          canEdit && props.onRoleChange
            ? (role) => {
                changeRole(member, role);
              }
            : undefined
        }
        onCopy={
          member.email && (person.self || canEdit)
            ? () => {
                void copyEmail(member);
              }
            : undefined
        }
        onRemove={
          canRemove
            ? () => {
                openConfirmation({
                  member,
                  kind: person.self ? "leave" : "remove",
                });
              }
            : undefined
        }
        onOpenSheet={() => {
          setSelection({ member });
        }}
        sheetOpen={selection?.member.id === member.id && !selection.closing}
      />
    );
  });

  const activeSelection = selection && resolveMember(props, selection.member);
  const sheetPerson =
    selection && memberPerson(props, activeSelection || selection.member);
  const editableSelection =
    activeSelection &&
    mayManage(props, activeSelection) &&
    !!props.onRoleChange;
  const activeConfirmation =
    confirmation && resolveMember(props, confirmation.member);
  const roleConfirmation =
    confirmation?.kind === "role"
      ? currentRoleChange(confirmation, roles, impactFor)
      : undefined;
  const confirmationOpen =
    !!activeConfirmation &&
    !confirmation.closing &&
    allows(props, activeConfirmation, confirmationIntent(confirmation)) &&
    (confirmation.kind !== "role" || !!roleConfirmation);
  const confirmationMember = activeConfirmation || confirmation?.member;
  // The dialog and its confirmation must use the same rendered effects,
  // even when a caller mutates its records before React renders again.
  const removalPreview =
    confirmation && confirmationMember && confirmation.kind !== "role"
      ? {
          kind: confirmation.kind,
          organization,
          member: {
            ...confirmationMember,
            impact: {
              ...confirmationMember.impact,
              agents: confirmationMember.impact.agents.map((agent) => ({
                ...agent,
              })),
            },
          },
        }
      : null;

  if (selection && !selection.closing && !activeSelection) {
    setSelection({ ...selection, closing: true });
  }
  if (confirmation && !confirmation.closing && !confirmationOpen) {
    setConfirmation({ ...confirmation, closing: true });
  }

  return (
    <div className={styles.roster} data-variant={variant} ref={root}>
      {table && (
        <header className={styles.top}>
          <div className={styles.crumb}>
            {settingsHref ? (
              <Link href={settingsHref}>
                {t.rich("ui.people.memberRoster.settings", {
                  organization,
                  name: (chunks) => <bdi>{chunks}</bdi>,
                })}
              </Link>
            ) : (
              <span>
                {t.rich("ui.people.memberRoster.settings", {
                  organization,
                  name: (chunks) => <bdi>{chunks}</bdi>,
                })}
              </span>
            )}
            <Icon icon={ChevronRight} className={styles.smallIcon} />
            <h1 className={styles.crumbTitle}>
              {t("ui.people.memberRoster.members")}
            </h1>
          </div>
        </header>
      )}
      {phone && (
        <h1 className={styles.phoneTitle}>
          {t.rich("ui.people.memberRoster.settings", {
            organization,
            name: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </h1>
      )}
      <div className={styles.body}>
        <Tray aria-labelledby={headingId}>
          <TrayHeader
            className={table ? styles.tableTrayHeader : undefined}
            icon={Users}
            heading={
              <h2 ref={heading} id={headingId} tabIndex={-1}>
                {t("ui.people.memberRoster.total", { total })}
              </h2>
            }
            actions={
              table && (
                <label className={styles.search}>
                  <Icon icon={Search} className={styles.smallIcon} />
                  <Input
                    ref={searchInput}
                    type="search"
                    size="sm"
                    aria-label={t("ui.people.memberRoster.searchMembers")}
                    placeholder={t("ui.people.memberRoster.search")}
                    autoComplete="off"
                    spellCheck={false}
                    className={styles.searchField}
                    value={search}
                    onChange={(event) => {
                      setSearch(event.currentTarget.value);
                    }}
                  />
                </label>
              )
            }
          />
          {header}
          <Card size={table ? undefined : "tight"}>
            <div className={styles.rosterContent} data-variant={variant}>
              {table ? (
                shown.length ? (
                  <table
                    role="table"
                    className={styles.table}
                    aria-label={t("ui.people.memberRoster.members")}
                  >
                    <thead role="rowgroup" className={styles.tableHeader}>
                      <tr role="row">
                        {Object.entries(columns).map(([column, key]) => (
                          <th scope="col" role="columnheader" key={column}>
                            {column === "actions" ? (
                              <span className={styles.visuallyHidden}>
                                {t(key)}
                              </span>
                            ) : (
                              t(key)
                            )}
                          </th>
                        ))}
                      </tr>
                    </thead>
                    <tbody role="rowgroup">{rows}</tbody>
                  </table>
                ) : (
                  <div className={styles.noMatch}>
                    <p role="status">
                      {search.trim()
                        ? t("ui.people.memberRoster.noMatch", {
                            query: `\u2068${search.trim()}\u2069`,
                            organization: `\u2068${organization}\u2069`,
                          })
                        : t("ui.people.memberRoster.empty", {
                            organization: `\u2068${organization}\u2069`,
                          })}
                    </p>
                    {search.trim() && (
                      <Link
                        render={<button type="button" />}
                        className={styles.clearSearch}
                        onClick={() => {
                          setSearch("");
                          searchInput.current?.focus();
                        }}
                      >
                        {t("ui.people.memberRoster.clearSearch")}
                      </Link>
                    )}
                  </div>
                )
              ) : (
                <ul
                  className={styles.list}
                  aria-label={t("ui.people.memberRoster.members")}
                >
                  {rows}
                </ul>
              )}
              {(!table || shown.length > 0) && (
                <div className={styles.footer}>
                  <Link href={allMembersHref}>
                    {t("ui.people.memberRoster.seeAll", { total })}
                    <Icon
                      icon={ChevronRight}
                      className={styles.footerChevron}
                    />
                  </Link>
                </div>
              )}
            </div>
          </Card>
          {footer}
        </Tray>
      </div>
      {phone && (
        <>
          {phoneLinks && (
            <div className={styles.phoneLinks}>
              <Link href={phoneLinks.inboxHref} className={styles.phoneLink}>
                <Icon icon={Inbox} className={styles.linkIcon} />
                <span>
                  {t("ui.people.memberRoster.inbox", {
                    count: phoneLinks.requests,
                  })}
                </span>
                <Icon icon={ChevronRight} className={styles.rowChevron} />
              </Link>
            </div>
          )}
        </>
      )}
      {selection && sheetPerson && (
        <MemberDetailsSheet
          member={activeSelection || selection.member}
          person={sheetPerson}
          roles={roles}
          canManage={!!editableSelection}
          open={!!activeSelection && !selection.closing}
          onRoleChange={(role) => {
            selectInSheet({ kind: "role", role });
          }}
          onRemove={
            activeSelection &&
            allows(props, activeSelection, {
              kind: sheetPerson.self ? "leave" : "remove",
            })
              ? () => {
                  selectInSheet({
                    kind: sheetPerson.self ? "leave" : "remove",
                  });
                }
              : undefined
          }
          onClose={() => {
            closeSelection();
          }}
          onClosed={finishSelection}
          finalFocus={() => focusMember(selection.member.id, "sheet")}
        />
      )}
      {confirmation &&
        confirmationMember &&
        (confirmation.kind === "role" ? (
          <RoleImpactDialog
            person={memberPerson(props, confirmationMember)}
            currentLabel={roleLabel(roles, confirmationMember.role)}
            option={roleConfirmation?.option ?? confirmation.option}
            impact={roleConfirmation?.impact ?? confirmation.impact}
            open={confirmationOpen}
            onOpenChange={(next) => {
              if (!next) closeConfirmation();
            }}
            onOpenChangeComplete={(next) => {
              if (!next) finishConfirmation();
            }}
            onConfirm={confirm}
          />
        ) : (
          removalPreview && (
            <RemovalDialog
              member={removalPreview.member}
              person={memberPerson(props, removalPreview.member)}
              kind={removalPreview.kind}
              open={confirmationOpen}
              onClose={closeConfirmation}
              onClosed={finishConfirmation}
              onConfirm={confirm}
            />
          )
        ))}
      <ToastRegion toaster={toaster} />
    </div>
  );
}
