"use client";

import type { WritesClosed } from "../../api/space-settings";
import { useTranslations } from "#translator";
import { Opening } from "../../shell/opening";
import { useRouter, useSearchParams } from "next/navigation";
import {
  startTransition,
  useEffect,
  useEffectEvent,
  useRef,
  useState,
  type ReactNode,
} from "react";

import {
  droppedWrite,
  newIdempotencyKey,
  refusalText,
  thrownWrite,
} from "../../shell/action-result";
import {
  PhoneWorkspaceFooter,
  useAppFrameCompact,
} from "../../shell/app-frame";
import { routePath } from "../../routes";
import type { RouteNavigation } from "../../shell/route-navigation";
import {
  agentAsMember,
  spaceRoleName,
  type AddPersonCandidate,
  type MemberChange,
  type MemberDialog,
  type RosterAgent,
  type RosterPerson,
  type SpaceRole,
  type WaitingMemberItem,
} from "../../views/spaces/spaces/members/members-model";
import {
  MembersAddDock,
  MembersView,
  type MembersAddress,
} from "../../views/spaces/spaces/members/members-view";
import type { RemovalData } from "../../views/spaces/spaces/remove-someone/remove-someone-view";
import {
  addMemberAction,
  changeMemberAction,
  leaveSpaceAction,
  removeMemberAction,
} from "../actions/space-members";
import {
  apiRole,
  buildLeaveData,
  buildRemovalData,
  leaveRecipients,
  memberActionRefusal,
  membersAddress,
  membersSearch,
  offerCurrentRecipients,
  queryPatchFromAddress,
  type MembersQuery,
} from "./space-members-data";
import { useAddressQuery } from "./use-address-query";
import { usePhone } from "./use-phone";
import type { AgentMemberSpace } from "./agents-data";
import type { ConnectCheck } from "./use-join-control";
import { useSpaceJoin } from "./use-space-join";
import { useAppRefresh } from "../../shell/navigation";

const noop = () => {};

function isRedirect(error: unknown): boolean {
  return (
    typeof error === "object" &&
    error !== null &&
    "digest" in error &&
    typeof error.digest === "string" &&
    error.digest.startsWith("NEXT_REDIRECT")
  );
}

export function SpaceMembersClient({
  namespace,
  space,
  reader,
  navigation,
  webBase,
  connectCheck,
  rows,
  waiting,
  waitingInbox,
  waitingIncomplete,
  query,
  add,
  spaceBanner,
  personalSpaceLineEnd,
  addPeopleOutside,
  spaceMembersEnd,
}: {
  namespace: {
    id: string;
    slug: string;
    name: string;
    kind: "org" | "personal";
  };
  space: {
    id: string;
    slug: string;
    name: string;
    closed?: WritesClosed;
    holdSentence?: string;
    /** The reader's own role. */
    role: AgentMemberSpace["role"];
  };
  reader?: string;
  navigation: RouteNavigation;
  webBase: string;
  connectCheck: ConnectCheck;
  rows: readonly RosterPerson[];
  waiting?: readonly WaitingMemberItem[];
  waitingInbox?: string;
  waitingIncomplete?: boolean;
  query: MembersQuery;
  add?: {
    candidates: readonly AddPersonCandidate[];
    availableRoles: readonly SpaceRole[];
    defaultRole?: SpaceRole;
    searchLabel: string;
  };
  spaceBanner?: ReactNode;
  personalSpaceLineEnd?: ReactNode;
  addPeopleOutside?: ReactNode;
  spaceMembersEnd?: ReactNode;
}) {
  const t = useTranslations();
  const router = useRouter();
  const refresh = useAppRefresh();
  const narrow = usePhone();
  const compact = useAppFrameCompact();
  const phone = narrow || compact;
  const join = useSpaceJoin({
    namespace,
    space: {
      id: space.id,
      slug: space.slug,
      name: space.name,
      role: space.role,
    },
    webBase,
    check: connectCheck,
    navigation,
    phone,
  });
  const [shownQuery, changeQuery] = useAddressQuery(query, membersSearch);
  const [record, setRecord] = useState<string>();
  const [dialog, setDialog] = useState<MemberDialog>();
  const [removal, setRemoval] = useState<RemovalData>();
  const [confirmPending, setConfirmPending] = useState(false);
  const [confirmError, setConfirmError] = useState<string>();
  const [previewPending, setPreviewPending] = useState(false);
  const [previewError, setPreviewError] = useState<string>();
  const [previewReset, setPreviewReset] = useState<{
    id: number;
    recipients: Readonly<Record<string, string>>;
  }>();
  const [receipt, setReceipt] = useState<ReactNode>();
  const [refusal, setRefusal] = useState<string>();
  const inFlightRef = useRef(false);
  const leavePreviewSeqRef = useRef(0);
  const previewResetSeqRef = useRef(0);
  const lastReviewedRef = useRef<
    | { data: RemovalData; recipients: Readonly<Record<string, string>> }
    | undefined
  >(undefined);
  const pendingRecipientsRef = useRef<Readonly<Record<string, string>>>({});
  const writeUnresolvedRef = useRef(false);
  const recheckLeaveRef = useRef(false);
  const confirmKeyRef = useRef<{ scope: string; key: string } | undefined>(
    undefined,
  );
  const addKeysRef = useRef(new Map<string, string>());
  const roleKeysRef = useRef(new Map<string, { role: string; key: string }>());

  const canAddAgent = !space.closed && namespace.kind !== "personal";
  const onAgentsTab = shownQuery.show === "agents";
  const showPhoneAddDock = Boolean(
    compact &&
    phone &&
    !space.closed &&
    namespace.kind !== "personal" &&
    !record &&
    (onAgentsTab
      ? canAddAgent
      : add && navigation.permissions?.has("write_content") && rows.length > 0),
  );

  const leaveRequestsCopy = {
    label: (count: number) =>
      t("web.spaceManage.leave.requestsPassingOn", { count }),
    fallback: t("web.spaceManage.leave.requestsFallback"),
  };

  function clearConfirmationState() {
    leavePreviewSeqRef.current += 1;
    confirmKeyRef.current = undefined;
    lastReviewedRef.current = undefined;
    pendingRecipientsRef.current = {};
    writeUnresolvedRef.current = false;
    recheckLeaveRef.current = false;
    setPreviewPending(false);
    setPreviewError(undefined);
    setPreviewReset(undefined);
    setConfirmPending(false);
    setConfirmError(undefined);
    setRemoval(undefined);
    setDialog(undefined);
  }

  function confirmKeyFor(scope: string): string {
    if (confirmKeyRef.current?.scope === scope) {
      return confirmKeyRef.current.key;
    }
    const key = newIdempotencyKey();
    confirmKeyRef.current = { scope, key };
    return key;
  }

  function handleAddress(next: MembersAddress) {
    setRecord(next.record);
    changeQuery(queryPatchFromAddress(next, shownQuery));
  }

  async function refreshLeavePreview(
    person: RosterPerson,
    recipients: Readonly<Record<string, string>>,
    keepError?: boolean,
  ) {
    const seq = ++leavePreviewSeqRef.current;
    pendingRecipientsRef.current = recipients;
    if (!writeUnresolvedRef.current && !keepError) {
      setConfirmError(undefined);
    }
    setPreviewPending(true);
    setPreviewError(undefined);
    const goals: Record<string, string> = {};
    let requests: string | undefined;
    for (const [key, value] of Object.entries(recipients)) {
      if (key.startsWith("goal:") && value) {
        goals[key.slice("goal:".length)] = value;
      } else if (key === "requests" && value) {
        requests = value;
      }
    }
    try {
      const answer = await leaveSpaceAction({
        namespace: namespace.id,
        space: space.id,
        idempotencyKey: newIdempotencyKey(),
        ...(Object.keys(goals).length > 0 ? { goals } : {}),
        ...(requests ? { requests } : {}),
      });
      if (seq !== leavePreviewSeqRef.current) return;
      if (answer.ok && answer.value.kind === "preview") {
        const nextData = buildLeaveData(
          t,
          answer.value,
          person,
          rows,
          leaveRequestsCopy,
          requests,
        );
        setRemoval(nextData);
        lastReviewedRef.current = { data: nextData, recipients };
        setPreviewPending(false);
        setPreviewError(undefined);
        return;
      }
      setPreviewPending(false);
      const refused = !answer.ok && answer.code === "validation.failed";
      setPreviewError(
        (refused ? answer.detail : undefined) ??
          t("web.spaceManage.removeSomeone.previewRefreshFailed"),
      );
      if (refused) refresh();
    } catch {
      if (seq !== leavePreviewSeqRef.current) return;
      setPreviewPending(false);
      setPreviewError(t("web.spaceManage.removeSomeone.previewRefreshFailed"));
    }
  }

  function restoreLeavePreview() {
    leavePreviewSeqRef.current += 1;
    setPreviewPending(false);
    setPreviewError(undefined);
    const last = lastReviewedRef.current;
    if (!last) return;
    setRemoval(last.data);
    previewResetSeqRef.current += 1;
    setPreviewReset({
      id: previewResetSeqRef.current,
      recipients: last.recipients,
    });
  }

  async function openLeaveDialog(person: RosterPerson) {
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    leavePreviewSeqRef.current += 1;
    confirmKeyRef.current = undefined;
    setConfirmPending(false);
    setConfirmError(undefined);
    setReceipt(undefined);
    setRefusal(undefined);
    try {
      const answer = await leaveSpaceAction({
        namespace: namespace.id,
        space: space.id,
        idempotencyKey: newIdempotencyKey(),
      });
      if (!answer.ok) {
        setRemoval({
          agents: [],
          goals: [],
          refusalCode: answer.code,
          refusal: memberActionRefusal(
            t,
            answer,
            t("web.spaceManage.leave.loadError", { brand: t("brand") }),
            {
              action: "leave",
              spaceName: space.name,
            },
          ),
        });
        setDialog({ kind: "leave", id: person.id });
        return;
      }
      if (answer.value.kind === "left") {
        clearConfirmationState();
        const base = webBase.replace(/\/+$/u, "");
        const href = routePath("namespace", { namespace: namespace.slug });
        router.replace(new URL(base + href).pathname);
        router.refresh();
        return;
      }
      const data = buildLeaveData(
        t,
        answer.value,
        person,
        rows,
        leaveRequestsCopy,
      );
      lastReviewedRef.current = { data, recipients: {} };
      pendingRecipientsRef.current = {};
      setPreviewPending(false);
      setPreviewError(undefined);
      setPreviewReset(undefined);
      setRemoval(data);
      setDialog({ kind: "leave", id: person.id });
    } catch (error) {
      if (isRedirect(error)) return;
      setRemoval({
        agents: [],
        goals: [],
        refusal: t("web.spaceManage.leave.loadError", { brand: t("brand") }),
      });
      setDialog({ kind: "leave", id: person.id });
    } finally {
      inFlightRef.current = false;
    }
  }

  async function openRemoveDialog(person: RosterPerson) {
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    confirmKeyRef.current = undefined;
    setConfirmPending(false);
    setConfirmError(undefined);
    setReceipt(undefined);
    setRefusal(undefined);
    try {
      const answer = await removeMemberAction({
        namespace: namespace.id,
        space: space.id,
        member: person.id,
        idempotencyKey: newIdempotencyKey(),
      });
      if (!answer.ok) {
        setRemoval({
          agents: [],
          goals: [],
          refusal: memberActionRefusal(
            t,
            answer,
            t("web.spaceManage.membersClient.removeLoadError", {
              brand: t("brand"),
            }),
            {
              action: "remove",
              targetName: person.name,
              spaceName: space.name,
            },
          ),
        });
        setDialog({ kind: "remove", id: person.id });
        return;
      }
      if (answer.value.kind === "removed") {
        startTransition(() => {
          clearConfirmationState();
          setRecord(undefined);
          setReceipt(
            t.rich("web.spaceManage.membersClient.removedReceipt", {
              person: person.name,
              space: space.name,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            }),
          );
          router.refresh();
        });
        return;
      }
      setRemoval(buildRemovalData(t, answer.value, person));
      setDialog({ kind: "remove", id: person.id });
    } catch (error) {
      if (isRedirect(error)) return;
      setRemoval({
        agents: [],
        goals: [],
        refusal: t("web.spaceManage.membersClient.removeLoadError", {
          brand: t("brand"),
        }),
      });
      setDialog({ kind: "remove", id: person.id });
    } finally {
      inFlightRef.current = false;
    }
  }

  async function openViewerDialog(
    person: RosterPerson,
    member: { member: string; sponsor?: string },
  ) {
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    confirmKeyRef.current = undefined;
    setConfirmPending(false);
    setConfirmError(undefined);
    setReceipt(undefined);
    setRefusal(undefined);
    try {
      const answer = await changeMemberAction({
        namespace: namespace.id,
        space: space.id,
        ...member,
        role: "viewer",
        confirm: false,
        idempotencyKey: newIdempotencyKey(),
      });
      if (!answer.ok) {
        setRemoval({
          agents: [],
          goals: [],
          refusal: memberActionRefusal(
            t,
            answer,
            t("web.spaceManage.membersClient.changeLoadError", {
              brand: t("brand"),
            }),
            {
              action: "changeRole",
              targetName: person.name,
              spaceName: space.name,
              agent: isAgent(person.id),
            },
          ),
        });
        setDialog({ kind: "viewer", id: person.id });
        return;
      }
      if (answer.value.kind === "changed") {
        clearConfirmationState();
        setReceipt(
          t.rich("web.spaceManage.membersClient.nowViewerReceipt", {
            person: person.name,
            bdi: (chunks) => <bdi>{chunks}</bdi>,
          }),
        );
        router.refresh();
        return;
      }
      setRemoval(buildRemovalData(t, answer.value, person));
      setDialog({ kind: "viewer", id: person.id });
    } catch (error) {
      if (isRedirect(error)) return;
      setRemoval({
        agents: [],
        goals: [],
        refusal: t("web.spaceManage.membersClient.changeLoadError", {
          brand: t("brand"),
        }),
      });
      setDialog({ kind: "viewer", id: person.id });
    } finally {
      inFlightRef.current = false;
    }
  }

  function handleDialog(next?: MemberDialog) {
    if (confirmPending) return;
    if (!next) {
      const hadUnansweredConfirm = confirmKeyRef.current !== undefined;
      clearConfirmationState();
      if (hadUnansweredConfirm) refresh();
      return;
    }
    if (next.kind === "leave") {
      const person = rows.find((entry) => entry.id === next.id && !entry.left);
      if (person) void openLeaveDialog(person);
      return;
    }
    if (next.kind === "remove") {
      const person = rows.find((entry) => entry.id === next.id && !entry.left);
      if (person) void openRemoveDialog(person);
      return;
    }
    confirmKeyRef.current = undefined;
    setConfirmError(undefined);
    setRemoval(undefined);
    setDialog(next);
  }

  async function handleAdd(person: AddPersonCandidate, role?: SpaceRole) {
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    setReceipt(undefined);
    setRefusal(undefined);
    try {
      const addKey = `${space.id}|${person.id}|${role ?? ""}`;
      const idempotencyKey =
        addKeysRef.current.get(addKey) ?? newIdempotencyKey();
      addKeysRef.current.set(addKey, idempotencyKey);
      const answer = await addMemberAction({
        namespace: namespace.id,
        space: space.id,
        person: person.id,
        ...(role === undefined ? {} : { role: apiRole(role) }),
        idempotencyKey,
      });
      if (answer.ok || answer.code !== "unavailable") {
        addKeysRef.current.delete(addKey);
      }
      if (!answer.ok) {
        if (answer.code === "unavailable") router.refresh();
        setRefusal(
          memberActionRefusal(
            t,
            answer,
            t("web.spaceManage.membersClient.addError", { brand: t("brand") }),
            {
              action: "add",
              targetName: person.name,
              spaceName: space.name,
            },
          ),
        );
        return;
      }
      setReceipt(
        t.rich("web.spaceManage.membersClient.addedReceipt", {
          person: person.name,
          space: space.name,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
        }),
      );
      router.refresh();
    } catch (error) {
      if (isRedirect(error)) return;
      const dropped = thrownWrite(error);
      if (dropped.kind === "unknown") router.refresh();
      setRefusal(
        "messageKey" in dropped
          ? (refusalText(t, dropped) ?? dropped.message)
          : t("web.spaceManage.membersClient.addError", { brand: t("brand") }),
      );
    } finally {
      inFlightRef.current = false;
    }
  }

  function isAgent(id: string) {
    return rows.some((entry) => entry.agents.some((agent) => agent.id === id));
  }

  // The preview and confirmation use the same stable IDs.
  function roleSubject(id: string) {
    for (const person of rows) {
      if (person.left) continue;
      if (person.id === id) return { person, member: { member: person.id } };
      const agent = person.agents.find((entry) => entry.id === id);
      if (agent)
        return {
          person: agentAsMember(agent),
          member: { member: agent.id, sponsor: person.id },
        };
    }
    return undefined;
  }

  async function handleRole(
    target: RosterPerson | RosterAgent,
    role: SpaceRole,
  ) {
    const subject = roleSubject(target.id);
    if (!subject || target.role === role || inFlightRef.current) return;
    if (role === "Viewer") {
      void openViewerDialog(subject.person, subject.member);
      return;
    }
    inFlightRef.current = true;
    setReceipt(undefined);
    setRefusal(undefined);
    try {
      const targetKey = target.id;
      const nextRole = apiRole(role);
      const previous = roleKeysRef.current.get(targetKey);
      const idempotencyKey =
        previous?.role === nextRole ? previous.key : newIdempotencyKey();
      roleKeysRef.current.set(targetKey, {
        role: nextRole,
        key: idempotencyKey,
      });
      const answer = await changeMemberAction({
        namespace: namespace.id,
        space: space.id,
        ...subject.member,
        role: nextRole,
        idempotencyKey,
      });
      if (answer.ok || answer.code !== "unavailable") {
        roleKeysRef.current.delete(targetKey);
      }
      if (!answer.ok) {
        if (answer.code === "unavailable") router.refresh();
        setRefusal(
          answer.code === "unavailable"
            ? (refusalText(t, answer) ?? droppedWrite().message)
            : memberActionRefusal(
                t,
                answer,
                t("web.spaceManage.membersClient.changeRoleError", {
                  brand: t("brand"),
                }),
                {
                  action: "changeRole",
                  targetName: target.name,
                  spaceName: space.name,
                  agent: isAgent(target.id),
                },
              ),
        );
        return;
      }
      const actualRole =
        answer.value.kind === "changed" ? answer.value.role : nextRole;
      setReceipt(
        t.rich("web.spaceManage.membersClient.nowRoleReceipt", {
          person: target.name,
          role: spaceRoleName(t, actualRole),
          bdi: (chunks) => <bdi>{chunks}</bdi>,
        }),
      );
      router.refresh();
    } catch (error) {
      if (isRedirect(error)) return;
      const dropped = thrownWrite(error);
      if (dropped.kind === "unknown") router.refresh();
      setRefusal(
        "messageKey" in dropped
          ? (refusalText(t, dropped) ?? dropped.message)
          : t("web.spaceManage.membersClient.changeRoleError", {
              brand: t("brand"),
            }),
      );
    } finally {
      inFlightRef.current = false;
    }
  }

  async function handleConfirmChange(
    change: MemberChange,
    recipients: Readonly<Record<string, string>>,
  ) {
    if (inFlightRef.current) return;
    if (change.kind === "leave") {
      const goals: Record<string, string> = {};
      let requests: string | undefined;
      for (const [key, value] of Object.entries(recipients)) {
        if (key.startsWith("goal:") && value) {
          goals[key.slice("goal:".length)] = value;
        } else if (key === "requests" && value) {
          requests = value;
        }
      }
      const confirmation = removal?.confirmation;
      const scope = JSON.stringify({
        kind: "leave",
        goals,
        requests,
        confirmation,
      });
      const idempotencyKey = confirmKeyFor(scope);
      inFlightRef.current = true;
      setConfirmPending(true);
      setConfirmError(undefined);
      let redirecting = false;
      try {
        const answer = await leaveSpaceAction({
          namespace: namespace.id,
          space: space.id,
          confirm: true,
          confirmation,
          idempotencyKey,
          ...(Object.keys(goals).length > 0 ? { goals } : {}),
          ...(requests ? { requests } : {}),
        });
        if (answer.ok && answer.value.kind === "preview") {
          writeUnresolvedRef.current = false;
          confirmKeyRef.current = undefined;
          const person = rows.find((entry) => entry.id === leaveId);
          if (!person) return;
          const data = buildLeaveData(
            t,
            answer.value,
            person,
            rows,
            leaveRequestsCopy,
            requests,
          );
          setRemoval(data);
          lastReviewedRef.current = { data, recipients };
          pendingRecipientsRef.current = recipients;
          return;
        }
        if (answer.ok) {
          redirecting = true;
          clearConfirmationState();
          const base = webBase.replace(/\/+$/u, "");
          const href = routePath("namespace", { namespace: namespace.slug });
          router.replace(new URL(base + href).pathname);
          router.refresh();
          return;
        }
        if (answer.code === "unavailable") {
          writeUnresolvedRef.current = true;
          setConfirmError(
            refusalText(t, answer) ??
              t("web.spaceManage.leave.unavailable", { brand: t("brand") }),
          );
          return;
        }
        writeUnresolvedRef.current = false;
        confirmKeyRef.current = undefined;
        if (answer.code === "space.last_owner") {
          setRemoval({
            agents: [],
            goals: [],
            refusalCode: answer.code,
            refusal: memberActionRefusal(
              t,
              answer,
              t("web.spaceManage.leave.confirmError", { brand: t("brand") }),
              { action: "leave", spaceName: space.name },
            ),
          });
          return;
        }
        if (answer.code === "validation.failed") {
          pendingRecipientsRef.current = recipients;
          recheckLeaveRef.current = true;
          refresh();
        }
        setConfirmError(
          memberActionRefusal(
            t,
            answer,
            t("web.spaceManage.leave.confirmError", { brand: t("brand") }),
            {
              action: "leave",
              spaceName: space.name,
            },
          ),
        );
      } catch (error) {
        if (isRedirect(error)) {
          redirecting = true;
          return;
        }
        writeUnresolvedRef.current = true;
        setConfirmError(
          t("web.spaceManage.leave.unavailable", { brand: t("brand") }),
        );
      } finally {
        inFlightRef.current = false;
        if (!redirecting) setConfirmPending(false);
      }
      return;
    }
    const subject = roleSubject(change.id);
    if (!subject) return;
    const { person } = subject;

    const confirmation = removal?.confirmation;
    const scope = `${change.kind}:${person.id}:${confirmation ?? ""}`;
    const idempotencyKey = confirmKeyFor(scope);
    inFlightRef.current = true;
    setConfirmPending(true);
    setConfirmError(undefined);

    let keepPending = false;
    const showChanged = (preview: Parameters<typeof buildRemovalData>[1]) => {
      confirmKeyRef.current = undefined;
      setRemoval(buildRemovalData(t, preview, person));
    };
    try {
      if (change.kind === "viewer") {
        const answer = await changeMemberAction({
          namespace: namespace.id,
          space: space.id,
          ...subject.member,
          role: "viewer",
          confirm: true,
          confirmation,
          idempotencyKey,
        });
        if (answer.ok && answer.value.kind === "preview") {
          showChanged(answer.value);
          return;
        }
        if (answer.ok) {
          roleKeysRef.current.delete(person.id);
          clearConfirmationState();
          setRefusal(undefined);
          setReceipt(
            t.rich("web.spaceManage.membersClient.nowViewerReceipt", {
              person: person.name,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            }),
          );
          router.refresh();
          return;
        }
        if (answer.code === "unavailable") {
          setConfirmError(
            refusalText(t, answer) ??
              t("web.spaceManage.membersClient.unavailable", {
                brand: t("brand"),
              }),
          );
          return;
        }
        confirmKeyRef.current = undefined;
        setConfirmError(
          memberActionRefusal(
            t,
            answer,
            t("web.spaceManage.membersClient.changeRoleError", {
              brand: t("brand"),
            }),
            {
              action: "changeRole",
              targetName: person.name,
              spaceName: space.name,
              agent: isAgent(person.id),
            },
          ),
        );
        return;
      }

      const answer = await removeMemberAction({
        namespace: namespace.id,
        space: space.id,
        ...subject.member,
        confirm: true,
        confirmation,
        idempotencyKey,
      });
      if (answer.ok && answer.value.kind === "preview") {
        showChanged(answer.value);
        return;
      }
      if (answer.ok) {
        keepPending = true;
        roleKeysRef.current.delete(person.id);
        const prefix = `${space.id}|${person.id}|`;
        for (const key of addKeysRef.current.keys()) {
          if (key.startsWith(prefix)) addKeysRef.current.delete(key);
        }
        // The dialog and receipt wait for the reread, so no list shows the removed person.
        startTransition(() => {
          clearConfirmationState();
          setRecord(undefined);
          setRefusal(undefined);
          setReceipt(
            t.rich("web.spaceManage.membersClient.removedReceipt", {
              person: person.name,
              space: space.name,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            }),
          );
          router.refresh();
        });
        return;
      }
      if (answer.code === "unavailable") {
        setConfirmError(
          refusalText(t, answer) ??
            t("web.spaceManage.membersClient.unavailable", {
              brand: t("brand"),
            }),
        );
        return;
      }
      confirmKeyRef.current = undefined;
      setConfirmError(
        memberActionRefusal(
          t,
          answer,
          t("web.spaceManage.membersClient.removeError", { brand: t("brand") }),
          {
            action: "remove",
            targetName: person.name,
            spaceName: space.name,
          },
        ),
      );
    } catch (error) {
      if (isRedirect(error)) {
        keepPending = true;
        return;
      }
      setConfirmError(
        t("web.spaceManage.membersClient.unavailable", { brand: t("brand") }),
      );
    } finally {
      inFlightRef.current = false;
      if (!keepPending) setConfirmPending(false);
    }
  }

  const targetGoneRefusal =
    dialog &&
    "id" in dialog &&
    removal?.refusal &&
    !rows.some(
      (entry) =>
        !entry.left &&
        (entry.id === dialog.id ||
          entry.agents.some((agent) => agent.id === dialog.id)),
    )
      ? removal.refusal
      : undefined;

  const leaveId =
    space.closed !== "archived" &&
    namespace.kind !== "personal" &&
    reader &&
    rows.some((entry) => !entry.left && entry.id === reader)
      ? reader
      : undefined;

  function stillEligible(picks: Readonly<Record<string, string>>) {
    const ids = new Set(
      leaveRecipients(rows, leaveId ?? "").map(({ id }) => id),
    );
    return Object.fromEntries(
      Object.entries(picks).filter(([, id]) => ids.has(id)),
    );
  }

  // After a refused leave, the fresh roster says which picks still stand.
  const recheckLeave = useEffectEvent(() => {
    if (!recheckLeaveRef.current) return;
    recheckLeaveRef.current = false;
    const self = rows.find((entry) => entry.id === leaveId && !entry.left);
    if (self) {
      const picks = stillEligible(pendingRecipientsRef.current);
      void refreshLeavePreview(self, picks, true);
    }
  });
  useEffect(() => {
    recheckLeave();
  }, [rows]);

  // The sidebar's actions come here as `?open=`, which goes once acted on, so a reload stays shut.
  const asked = useSearchParams().get("open");
  const openAsked = useEffectEvent((what: string) => {
    const url = new URL(window.location.href);
    url.searchParams.delete("open");
    // Pass null, not history.state, or Next's router never learns the URL.
    window.history.replaceState(null, "", url);
    if (what === "join") join.open();
    const self = rows.find((entry) => entry.id === leaveId && !entry.left);
    if (what === "leave" && self) void openLeaveDialog(self);
  });
  useEffect(() => {
    if (!asked) return;
    // On a document load Next patches replaceState in an effect that runs after this one.
    const timer = window.setTimeout(() => {
      openAsked(asked);
    });
    return () => {
      window.clearTimeout(timer);
    };
  }, [asked]);

  const view = (
    <MembersView
      phone={phone}
      navigation={navigation}
      webBase={webBase}
      namespace={namespace.slug}
      spaceId={space.id}
      spaceSlug={space.slug}
      space={space.name}
      spaceHeld={space.closed === "held"}
      spaceArchived={space.closed === "archived"}
      unavailableReason={
        space.closed === "held"
          ? (space.holdSentence ?? t("web.spaceManage.membersClient.spaceHeld"))
          : undefined
      }
      leaveId={leaveId}
      readerId={reader}
      organization={namespace.name}
      personal={
        namespace.kind === "personal" && reader
          ? { holderId: reader }
          : undefined
      }
      spaceBanner={spaceBanner}
      personalSpaceLineEnd={personalSpaceLineEnd}
      addPeopleOutside={addPeopleOutside}
      spaceMembersEnd={spaceMembersEnd}
      workspaceDock={showPhoneAddDock}
      rows={rows}
      waiting={waiting}
      waitingInbox={waitingInbox}
      waitingIncomplete={waitingIncomplete}
      address={membersAddress(shownQuery, { record })}
      dialog={targetGoneRefusal ? undefined : dialog}
      removal={
        dialog?.kind === "leave" && removal && !removal.refusal
          ? offerCurrentRecipients(removal, leaveRecipients(rows, dialog.id))
          : removal
      }
      add={add}
      onAddAgent={canAddAgent ? join.open : undefined}
      receipt={receipt}
      refusal={refusal ?? targetGoneRefusal}
      confirmPending={confirmPending}
      confirmError={confirmError}
      previewPending={previewPending}
      previewError={previewError}
      previewReset={previewReset}
      onAddress={handleAddress}
      onDialog={handleDialog}
      onRole={(target, role) => {
        void handleRole(target, role);
      }}
      onAdd={(person, role) => {
        void handleAdd(person, role);
      }}
      onChange={(change, recipients) => {
        void handleConfirmChange(change, recipients);
      }}
      onRefreshPreview={(recipients) => {
        const self = rows.find((entry) => entry.id === leaveId && !entry.left);
        if (self) void refreshLeavePreview(self, recipients);
      }}
      onRetryPreview={() => {
        const self = rows.find((entry) => entry.id === leaveId && !entry.left);
        if (!self) return;
        const picks = stillEligible(pendingRecipientsRef.current);
        void refreshLeavePreview(self, picks);
      }}
      onRestorePreview={restoreLeavePreview}
      onDecideJoin={noop}
      onAnswer={noop}
      onRetry={refresh}
    />
  );
  return (
    <>
      <Opening
        namespace={namespace.id}
        space={space.id}
        object={{ kind: "space", id: space.id }}
      />
      {view}
      {join.aside}
      {showPhoneAddDock && (
        <PhoneWorkspaceFooter>
          <MembersAddDock
            agent={onAgentsTab}
            label={
              onAgentsTab
                ? t("web.spaceManage.members.addAgent")
                : t("web.spaceManage.members.addPeople")
            }
            onAdd={() => {
              if (onAgentsTab) join.open();
              else handleDialog({ kind: "add" });
            }}
          />
        </PhoneWorkspaceFooter>
      )}
    </>
  );
}
