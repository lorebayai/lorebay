"use client";

import { writesClosed } from "../../api/space-settings";
import { useTranslations } from "#translator";
import { archiveEffect } from "../../views/spaces/spaces/space-archive-words";
import type { Translate } from "@lorebay/ui/messages";
import { CopyButton } from "@lorebay/ui/copy-button";
import { Banner } from "@lorebay/ui/banner";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { Notice } from "@lorebay/ui/notice";
import { isRedirectError } from "next/dist/client/components/redirect-error";
import { useRouter } from "next/navigation";
import {
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import type { ExportRecord } from "../../api/exports";

import {
  joinPromptAnswer,
  joiningRole,
  spaceAdders,
  type SpaceAdders,
  type ChangeSpaceInput,
  type JoiningRole,
  type JoinPromptAnswer,
  type JoinPromptTool,
} from "../../api/space-settings";
import type { SpaceMemberRole } from "../../api/space-members";
import { routePath } from "../../routes";
import { withPageQuery } from "../../routes/web-address";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { filled } from "../../slots";
import { joinTool } from "./join-tools";
import { TextLines } from "../../views/agents/join-prompt/connect-steps";
import {
  ConnectMessage,
  showMessageLabel,
  type MessageToolId,
} from "../../views/agents/join-prompt/connect-message";
import {
  AddressStep,
  ClaudeConnect,
  WaitingStatus,
  type JoinTool,
} from "../../views/agents/join-prompt/join-view";
import css from "./space-settings-client.module.css";
import { ActionDialog } from "../../shell/dialog-parts";
import type { RouteNavigation } from "../../shell/route-navigation";
import { settingsCompactViewport } from "../../shell/settings-frame";
import {
  slugFromSpaceHref,
  validateSpaceSlug,
} from "../../views/spaces/space-address";
import { spaceAddressMessages } from "../../views/spaces/space-words";
import { spaceRoleName } from "../../views/spaces/spaces/members/members-model";
import { PreviewChangedNotice } from "../../views/spaces/spaces/remove-someone/preview-changed-notice";
import {
  SpaceAddress,
  SpaceSettingsView,
  ToolName,
  type SpaceAdvancedSettings,
  type SpaceSetting,
  type SpaceSettingsConfirmation,
} from "../../views/spaces/spaces/space-settings/space-settings-view";
import { useExport } from "./use-export";
import { ExportRowFrame } from "../../views/export/export-row";
import {
  archiveSpaceAction,
  changeSpaceAction,
  deleteSpaceAction,
  rotateJoinCodeAction,
  type SpaceArchivePreview,
  type SpaceDeletionPreview,
} from "../actions/space-settings";
import { StartMove } from "../layouts/moved-address";
import { networkResult } from "./network-result";
import { useConnectWatch, type ConnectCheck } from "./use-join-control";

export interface SpaceSettingsNamespace {
  readonly id: string;
  readonly slug: string;
  readonly name: string;
  readonly kind: "org" | "personal";
}

export interface SpaceSettingsSpace {
  readonly id: string;
  readonly slug: string;
  readonly name: string;
  readonly role?: SpaceMemberRole | null;
  readonly about: string | null;
  readonly visibility: "open" | "private" | null;
  readonly joiningRole: JoiningRole;
  readonly adders: SpaceAdders;
  readonly state?: string;
  readonly held: boolean;
  readonly hold: { sentence: string } | null;
  readonly agentOk: boolean;
  readonly agentRole: "contributor" | "viewer";
}

export interface SpaceSettingsClientProps {
  readonly namespace: SpaceSettingsNamespace;
  readonly space: SpaceSettingsSpace;
  readonly joinPrompt: JoinPromptAnswer | null;
  readonly initialExport?: ExportRecord | null;
  readonly navigation: RouteNavigation;
  readonly webBase: string;
  readonly personal: boolean;
  readonly timeZone: string;
  readonly readAt: number;
  readonly connectCheck: ConnectCheck;
  readonly spaceBanner?: ReactNode;
  readonly visibilityConfirmNotice?: ReactNode;
  readonly spaceAdvancedSettings?: ReactNode;
}

const toolChoices: readonly { code: JoinPromptTool; label?: string }[] = [
  { code: "claude-code", label: "Claude Code" },
  { code: "claude-app", label: "Claude" },
  { code: "codex", label: "Codex" },
  { code: "cursor", label: "Cursor" },
  { code: "copilot-cli", label: "Copilot CLI" },
  { code: "gemini-cli", label: "Gemini CLI" },
  { code: "antigravity", label: "Antigravity" },
  { code: "other" },
];

type PendingOp =
  | { readonly kind: "edit"; readonly id: string }
  | { readonly kind: "reset"; readonly id: string }
  | { readonly kind: "code" }
  | { readonly kind: "connect" }
  | { readonly kind: "archive-preview" }
  | { readonly kind: "archive" }
  | { readonly kind: "delete-preview" }
  | { readonly kind: "delete" }
  | { readonly kind: "export" };

type ConfirmationState =
  | { readonly kind: "code"; readonly error?: string }
  | { readonly kind: "export"; readonly error?: string }
  | {
      readonly kind: "archive";
      readonly id: number;
      readonly counts: SpaceArchivePreview;
      readonly confirmation?: string;
      readonly changed?: boolean;
      readonly error?: string;
    }
  | {
      readonly kind: "delete";
      readonly id: number;
      readonly name: string;
      readonly counts: SpaceDeletionPreview;
      readonly error?: string;
    }
  | {
      readonly kind: "visibility";
      readonly value: "Open" | "Private";
      readonly error?: string;
    }
  | {
      readonly kind: "connect";
      readonly tool: JoinPromptTool;
      readonly label: string;
      readonly view: JoinTool;
      readonly prompt: string;
      /** Asked for by someone who already has a connected tool. */
      readonly shown?: boolean;
      /** Unset until something is copied. */
      readonly wait?: "waiting" | "checking" | "expired";
      readonly error?: string;
    };

function messageToolFor(code: string): MessageToolId | undefined {
  return code === "claude-code" || code === "codex" || code === "antigravity"
    ? code
    : undefined;
}

function toolLabelFor(t: Translate, code: string): string {
  const match = toolChoices.find((choice) => choice.code === code);
  if (!match) return code;
  return match.label ?? t("web.spaceManage.settingsClient.otherCompatibleTool");
}

function isJoinPromptTool(code: string): code is JoinPromptTool {
  return toolChoices.some((choice) => choice.code === code);
}

function formatSpaceAddress(
  webBase: string,
  namespaceSlug: string,
  spaceSlug: string,
): string {
  const parsed = new URL(webBase);
  const basePath = parsed.pathname.replace(/\/+$/u, "");
  return `${parsed.host}${basePath}${routePath("space", {
    namespace: namespaceSlug,
    space: spaceSlug,
  })}`;
}

function settingsAddress(
  webBase: string,
  namespaceSlug: string,
  spaceSlug: string,
): string {
  const base = webBase.replace(/\/+$/u, "");
  return new URL(
    base +
      routePath("space_settings", {
        namespace: namespaceSlug,
        space: spaceSlug,
      }),
  ).pathname;
}

function joinPromptEndpoint(
  webBase: string,
  namespaceId: string,
  spaceId: string,
  tool: JoinPromptTool,
  keep: boolean,
): string {
  const url = new URL(webBase.replace(/\/+$/u, "") + "/web/join-prompt");
  url.searchParams.set("namespace", namespaceId);
  // A slug can be renamed and then taken by another space; the ID stays this one.
  url.searchParams.set("space", spaceId);
  url.searchParams.set("tool", tool);
  url.searchParams.set("connect_step", "true");
  if (keep) url.searchParams.set("keep", "true");
  return url.toString();
}

async function fetchJoinPrompt(
  t: Translate,
  webBase: string,
  namespaceId: string,
  spaceId: string,
  tool: JoinPromptTool,
  /** A pick or a copy keeps the tool as the person's last. */
  keep = false,
): Promise<
  | { readonly ok: true; readonly answer: JoinPromptAnswer }
  | { readonly ok: false; readonly reload?: boolean; readonly detail: string }
> {
  const readError = t("web.spaceManage.settingsClient.joinPromptReadError", {
    brand: t("brand"),
  });
  try {
    const response = await fetch(
      joinPromptEndpoint(webBase, namespaceId, spaceId, tool, keep),
      { cache: "no-store" },
    );
    if (response.status === 401) {
      return {
        ok: false,
        reload: true,
        detail: t("web.spaceManage.settingsClient.signInAgainTool"),
      };
    }
    if (!response.ok) {
      const body = (await response.json().catch(() => null)) as {
        detail?: string;
      } | null;
      return {
        ok: false,
        detail: typeof body?.detail === "string" ? body.detail : readError,
      };
    }
    const parsed = joinPromptAnswer.safeParse(await response.json());
    if (!parsed.success || parsed.data.space.id !== spaceId) {
      return { ok: false, detail: readError };
    }
    return { ok: true, answer: parsed.data };
  } catch {
    return { ok: false, detail: readError };
  }
}

export function SpaceSettingsClient({
  namespace,
  space: initialSpace,
  joinPrompt: initialJoinPrompt,
  initialExport = null,
  navigation,
  webBase,
  personal,
  timeZone,
  readAt,
  connectCheck,
  spaceBanner,
  visibilityConfirmNotice,
  spaceAdvancedSettings,
}: SpaceSettingsClientProps) {
  const t = useTranslations();
  const router = useRouter();
  const startMove = useContext(StartMove);
  const phone = useMedia(settingsCompactViewport);

  const [space, setSpace] = useState(initialSpace);
  const [prevInitialSpace, setPrevInitialSpace] = useState(initialSpace);
  if (initialSpace !== prevInitialSpace) {
    setPrevInitialSpace(initialSpace);
    setSpace(initialSpace);
  }

  const [joinPrompt, setJoinPrompt] = useState(initialJoinPrompt);
  const [prevInitialJoinPrompt, setPrevInitialJoinPrompt] =
    useState(initialJoinPrompt);
  const [manualCopy, setManualCopy] = useState<string | undefined>();
  const [manualAttempt, setManualAttempt] = useState(0);
  if (initialJoinPrompt !== prevInitialJoinPrompt) {
    setPrevInitialJoinPrompt(initialJoinPrompt);
    setJoinPrompt(initialJoinPrompt);
    setManualCopy(undefined);
  }

  const currentPrompt = joinPrompt?.prompt ?? "";
  const latestPromptRef = useRef(currentPrompt);
  useEffect(() => {
    latestPromptRef.current = currentPrompt;
  }, [currentPrompt]);
  const connectChoiceSeqRef = useRef(0);

  const [edit, setEdit] = useState<string | undefined>();
  const [editError, setEditError] = useState<string | undefined>();
  const [saved, setSaved] = useState<string | undefined>();
  const [receipt, setReceipt] = useState<string | undefined>();
  const [refusal, setRefusal] = useState<string | undefined>();
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [pending, setPending] = useState<PendingOp | null>(null);
  const [confirmation, setConfirmation] = useState<
    ConfirmationState | undefined
  >();

  const inFlightRef = useRef(false);
  const archiveConfirmationRef = useRef({ id: 0, open: false });
  const archiveButton = useRef<HTMLButtonElement>(null);
  const deleteConfirmationRef = useRef({ id: 0, open: false });
  const returnToDeleteRef = useRef<
    { id: number; counts: SpaceDeletionPreview } | undefined
  >(undefined);
  const deleteButton = useRef<HTMLButtonElement>(null);
  const idempotencyKeysRef = useRef(
    new Map<string, { signature: string; key: string }>(),
  );

  function keyForWrite(slot: string, payload: unknown): string {
    const signature = JSON.stringify(payload);
    const existing = idempotencyKeysRef.current.get(slot);
    if (existing && existing.signature === signature) {
      return existing.key;
    }
    const key = newIdempotencyKey();
    idempotencyKeysRef.current.set(slot, { signature, key });
    return key;
  }

  function clearKeyAfterResult(slot: string, ok: boolean, code?: string) {
    if (ok || code !== "unavailable") {
      idempotencyKeysRef.current.delete(slot);
    }
  }

  function finishWrite(next: {
    id?: string;
    slug?: string;
    receipt?: string;
    refusal?: string;
  }) {
    const prevSlug = space.slug;
    if (next.id !== undefined) setSaved(next.id);
    setReceipt(next.receipt);
    setRefusal(next.refusal);
    startMove(() => {
      if (next.slug && next.slug !== prevSlug) {
        const href = withPageQuery(
          webBase,
          settingsAddress(webBase, namespace.slug, next.slug),
          new URLSearchParams(window.location.search),
        );
        router.replace(href);
      }
      router.refresh();
    });
  }

  function beginEdit(id?: string) {
    if (inFlightRef.current) return;
    if (edit && edit !== id) {
      idempotencyKeysRef.current.delete(`edit:${edit}`);
    }
    setEdit(id);
    setEditError(undefined);
    if (id !== undefined) {
      setSaved(undefined);
    }
  }

  async function savePatch(
    slot: string,
    rowId: string,
    mode: "edit" | "reset",
    patch: Omit<ChangeSpaceInput, "namespace" | "space">,
  ) {
    if (
      inFlightRef.current ||
      (closed && !(closed === "held" && patch.visibility === "open"))
    )
      return;
    inFlightRef.current = true;
    const key = keyForWrite(slot, {
      namespace: namespace.id,
      space: space.id,
      ...patch,
    });
    setPending({ kind: mode, id: rowId });
    if (mode === "edit" || edit === rowId) {
      setEditError(undefined);
    }
    setRefusal(undefined);
    setReceipt(undefined);

    try {
      const result = await networkResult(() =>
        changeSpaceAction({
          namespace: namespace.id,
          space: space.id,
          ...patch,
          idempotencyKey: key,
        }),
      );
      if (!result.ok) {
        clearKeyAfterResult(slot, false, result.code);
        const detail =
          refusalText(t, result) ??
          t("web.spaceManage.settingsClient.unavailable", {
            brand: t("brand"),
          });
        if (result.code === "space.name_changed") {
          setEdit(undefined);
          setEditError(undefined);
          setSaved(undefined);
          setRefusal(
            refusalText(t, result) ?? t("web.spaceManage.settings.nameChanged"),
          );
          router.refresh();
        } else if (rowId === "visibility") {
          setConfirmation((current) =>
            current?.kind === "visibility"
              ? { ...current, error: detail }
              : current,
          );
        } else if (mode === "edit" || edit === rowId) {
          setEditError(detail);
        } else {
          setRefusal(detail);
        }
        return;
      }
      clearKeyAfterResult(slot, true);
      const updated = result.value;
      setSpace({
        id: updated.id,
        slug: updated.slug,
        name: updated.name,
        role: updated.role ?? space.role,
        about: updated.about ?? null,
        visibility:
          updated.visibility === undefined
            ? space.visibility
            : updated.visibility,
        joiningRole: updated.settings?.joining_role ?? space.joiningRole,
        adders: updated.settings?.adders ?? space.adders,
        state: updated.state ?? space.state,
        held: updated.held ?? space.held,
        hold: updated.hold === undefined ? space.hold : updated.hold,
        agentOk: updated.agent_ok ?? space.agentOk,
        agentRole:
          updated.agent_role === "viewer"
            ? "viewer"
            : updated.agent_role === "contributor"
              ? "contributor"
              : space.agentRole,
      });
      if (mode === "edit" || edit === rowId) {
        setEdit(undefined);
        setEditError(undefined);
      }
      if (rowId === "visibility") setConfirmation(undefined);
      finishWrite({ id: rowId, slug: updated.slug });
    } finally {
      inFlightRef.current = false;
      setPending(null);
    }
  }

  async function submitToolChoice(code: string) {
    if (!joinPrompt || inFlightRef.current || !isJoinPromptTool(code)) return;
    connectChoiceSeqRef.current += 1;
    const label = toolLabelFor(t, code);
    inFlightRef.current = true;
    setPending({ kind: "edit", id: "tool" });
    setEditError(undefined);
    setRefusal(undefined);
    setReceipt(undefined);

    try {
      const result = await fetchJoinPrompt(
        t,
        webBase,
        namespace.id,
        space.id,
        code,
        true,
      );
      if (!result.ok) {
        if (result.reload) {
          window.location.reload();
          return;
        }
        setEditError(result.detail);
        return;
      }
      const next = result.answer;
      applyConnectAnswer(next);
      setEdit(undefined);
      setEditError(undefined);
      if (!next.connected_tool && next.connect_step !== null) {
        setConfirmation({
          kind: "connect",
          tool: code,
          label,
          view: joinTool(code, next, {
            namespaceSlug: namespace.slug,
            webBase,
          }),
          prompt: next.prompt,
        });
      }
    } finally {
      inFlightRef.current = false;
      setPending(null);
    }
  }

  function applyConnectAnswer(next: JoinPromptAnswer) {
    latestPromptRef.current = next.prompt;
    setJoinPrompt(
      (current) =>
        current && {
          ...next,
          connected_tool: next.connected_tool ?? current.connected_tool,
        },
    );
    setManualCopy(undefined);
    if (!next.connected_tool) return;
    setConfirmation(undefined);
    setReceipt(
      t("web.spaceManage.settingsClient.toolConnected", {
        tool: toolLabelFor(t, next.connected_tool),
      }),
    );
    setRefusal(undefined);
    setSaved(undefined);
  }

  function setWait(wait: "waiting" | "checking" | "expired", error?: string) {
    setConfirmation((current) =>
      current?.kind === "connect" ? { ...current, wait, error } : current,
    );
  }

  function onConnectCopy() {
    if (confirmation?.kind !== "connect") return;
    const seq = ++connectChoiceSeqRef.current;
    // A copy keeps the tool too; a failed save changes nothing on the page.
    void fetchJoinPrompt(
      t,
      webBase,
      namespace.id,
      space.id,
      confirmation.tool,
      true,
    ).then((result) => {
      if (!result.ok || seq !== connectChoiceSeqRef.current) return;
      setJoinPrompt((current) =>
        current
          ? { ...current, last_named_tool: result.answer.last_named_tool }
          : current,
      );
    });
    if (!confirmation.shown && confirmation.wait !== "checking")
      setWait("waiting");
  }

  async function showMessage(tool: MessageToolId) {
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    setRefusal(undefined);
    try {
      const result = await fetchJoinPrompt(
        t,
        webBase,
        namespace.id,
        space.id,
        tool,
      );
      if (!result.ok) {
        if (result.reload) window.location.reload();
        else setRefusal(result.detail);
        return;
      }
      setConfirmation({
        kind: "connect",
        tool,
        label: toolLabelFor(t, tool),
        view: joinTool(tool, result.answer, {
          namespaceSlug: namespace.slug,
          webBase,
        }),
        prompt: result.answer.prompt,
        shown: true,
      });
    } finally {
      inFlightRef.current = false;
    }
  }

  async function confirmConnect() {
    if (!joinPrompt || inFlightRef.current || confirmation?.kind !== "connect")
      return;
    inFlightRef.current = true;
    setPending({ kind: "connect" });
    setWait("checking");

    try {
      const result = await fetchJoinPrompt(
        t,
        webBase,
        namespace.id,
        space.id,
        confirmation.tool,
      );
      if (!result.ok) {
        if (result.reload) {
          window.location.reload();
          return;
        }
        setWait("expired", result.detail);
        return;
      }
      applyConnectAnswer(result.answer);
      setWait("expired");
    } finally {
      inFlightRef.current = false;
      setPending(null);
    }
  }

  const waitingFor =
    confirmation?.kind === "connect" && confirmation.wait === "waiting"
      ? confirmation.tool
      : undefined;
  useConnectWatch(
    waitingFor,
    connectCheck,
    async () => {
      if (!waitingFor) return undefined;
      const result = await fetchJoinPrompt(
        t,
        webBase,
        namespace.id,
        space.id,
        waitingFor,
      );
      if (!result.ok || !result.answer.connected_tool) return undefined;
      return () => {
        applyConnectAnswer(result.answer);
      };
    },
    () => {
      setWait("expired");
    },
  );

  async function confirmRotateJoinCode() {
    if (!joinPrompt || inFlightRef.current || confirmation?.kind !== "code")
      return;
    inFlightRef.current = true;
    const slot = "rotate-join-code";
    const key = keyForWrite(slot, {
      namespace: namespace.id,
      space: space.id,
    });
    setPending({ kind: "code" });
    setConfirmation((current) =>
      current?.kind === "code" ? { ...current, error: undefined } : current,
    );

    try {
      const result = await networkResult(() =>
        rotateJoinCodeAction({
          namespace: namespace.id,
          space: space.id,
          idempotencyKey: key,
        }),
      );
      if (!result.ok) {
        clearKeyAfterResult(slot, false, result.code);
        const detail =
          refusalText(t, result) ??
          t("web.spaceManage.settingsClient.unavailable", {
            brand: t("brand"),
          });
        setConfirmation((current) =>
          current?.kind === "code" ? { ...current, error: detail } : current,
        );
        return;
      }
      clearKeyAfterResult(slot, true);
      latestPromptRef.current = result.value.prompt;
      setJoinPrompt(
        (current) =>
          current && {
            ...result.value,
            connected_tool:
              result.value.connected_tool ?? current.connected_tool,
          },
      );
      setManualCopy(undefined);
      setConfirmation(undefined);
      finishWrite({
        receipt: t("web.spaceManage.settingsClient.newJoinCodeReceipt"),
      });
    } finally {
      inFlightRef.current = false;
      setPending(null);
    }
  }

  const closed = writesClosed(space);
  const archived = closed === "archived";
  const isOwner = space.role === "owner";
  const mayArchive = !archived && isOwner;
  const mayDelete = archived && isOwner;
  function closeExportConfirmation() {
    if (confirmation?.kind !== "export") {
      returnToDeleteRef.current = undefined;
      return;
    }
    const savedDelete = returnToDeleteRef.current;
    returnToDeleteRef.current = undefined;
    if (savedDelete && mayDelete) {
      deleteConfirmationRef.current = { id: savedDelete.id, open: true };
      setConfirmation({
        kind: "delete",
        id: savedDelete.id,
        counts: savedDelete.counts,
        name: space.name,
      });
      return;
    }
    setConfirmation(undefined);
  }

  const spaceExport = useExport({
    scope: {
      kind: "space",
      namespaceId: namespace.id,
      spaceId: space.id,
      name: space.name,
    },
    initial: initialExport,
    allowed: isOwner,
    webBase,
    timeZone,
    readAt,
    editing: edit !== undefined,
    lock: {
      inFlightRef,
      pending: pending?.kind === "export",
      onPendingChange: (active) => {
        setPending(active ? { kind: "export" } : null);
      },
    },
    confirmation: {
      open: confirmation?.kind === "export",
      error: confirmation?.kind === "export" ? confirmation.error : undefined,
      onOpen: () => {
        if (!inFlightRef.current) {
          returnToDeleteRef.current =
            confirmation?.kind === "delete"
              ? { id: confirmation.id, counts: confirmation.counts }
              : undefined;
          setConfirmation({ kind: "export" });
        }
      },
      onClose: closeExportConfirmation,
      onError: (error) => {
        setConfirmation((current) =>
          current?.kind === "export" ? { ...current, error } : current,
        );
      },
    },
  });

  async function requestArchive(confirmed?: {
    id: number;
    confirmation?: string;
  }) {
    if (!mayArchive || inFlightRef.current) return;
    const active = archiveConfirmationRef.current;
    if (confirmed && (!active.open || active.id !== confirmed.id)) return;
    inFlightRef.current = true;
    const confirm = confirmed !== undefined;
    const slot = confirm ? "archive" : "archive-preview";
    setPending({ kind: slot });
    setRefusal(undefined);
    setReceipt(undefined);
    setConfirmation((current) =>
      current?.kind === "archive" ? { ...current, error: undefined } : current,
    );
    const payload = {
      namespace: namespace.id,
      space: space.id,
      confirm,
      confirmation: confirmed?.confirmation,
    };
    try {
      const result = await networkResult(() =>
        archiveSpaceAction({
          ...payload,
          idempotencyKey: keyForWrite(slot, payload),
        }),
      );
      clearKeyAfterResult(slot, result.ok, result.ok ? undefined : result.code);
      if (!result.ok) {
        const detail =
          refusalText(t, result) ??
          t("web.spaceManage.settingsClient.unavailable", {
            brand: t("brand"),
          });
        if (confirm) {
          setConfirmation((current) =>
            current?.kind === "archive"
              ? { ...current, error: detail }
              : current,
          );
        } else setRefusal(detail);
      } else if (result.value.kind === "preview") {
        // A changed preview keeps the ID, so the open sheet isn't remounted.
        const id = confirmed?.id ?? archiveConfirmationRef.current.id + 1;
        archiveConfirmationRef.current = { id, open: true };
        const { counts, confirmation, changed } = result.value;
        setConfirmation({
          kind: "archive",
          id,
          counts,
          confirmation,
          changed,
        });
      } else {
        archiveConfirmationRef.current.open = false;
        const updated = result.value.space;
        setSpace((current) => ({
          ...current,
          state: updated.state ?? "archived",
        }));
        setConfirmation(undefined);
        setReceipt(
          t("web.spaceManage.archive.archivedReceipt", { space: updated.name }),
        );
        router.refresh();
      }
    } finally {
      inFlightRef.current = false;
      setPending(null);
    }
  }

  function requestDeletion(confirmed?: { id: number; name: string }) {
    if (!mayDelete || inFlightRef.current) return;
    const active = deleteConfirmationRef.current;
    if (confirmed && (!active.open || active.id !== confirmed.id)) return;
    inFlightRef.current = true;
    const confirm = confirmed !== undefined;
    const slot = confirm ? "delete" : "delete-preview";
    setPending({ kind: slot });
    setRefusal(undefined);
    setConfirmation((current) =>
      current?.kind === "delete" ? { ...current, error: undefined } : current,
    );
    const payload = {
      namespace: namespace.id,
      space: space.id,
      confirm,
      name: confirmed?.name,
    };
    let deleted = false;
    const run = async () => {
      try {
        const result = await networkResult(() =>
          deleteSpaceAction({
            ...payload,
            idempotencyKey: keyForWrite(slot, payload),
          }),
        );
        clearKeyAfterResult(
          slot,
          result.ok,
          result.ok ? undefined : result.code,
        );
        if (!result.ok) {
          const detail =
            refusalText(t, result) ??
            t("web.spaceManage.settingsClient.unavailable", {
              brand: t("brand"),
            });
          if (confirm) {
            setConfirmation((current) =>
              current?.kind === "delete"
                ? { ...current, error: detail }
                : current,
            );
          } else setRefusal(detail);
        } else {
          const id = deleteConfirmationRef.current.id + 1;
          deleteConfirmationRef.current = { id, open: true };
          setConfirmation({
            kind: "delete",
            id,
            name: space.name,
            counts: result.value.counts,
          });
        }
      } catch (error) {
        if (isRedirectError(error)) {
          deleted = true;
          throw error;
        }
        const message = t("web.spaceManage.settingsClient.unavailable", {
          brand: t("brand"),
        });
        if (confirm) {
          setConfirmation((current) =>
            current?.kind === "delete"
              ? { ...current, error: message }
              : current,
          );
        } else {
          setRefusal(message);
        }
      } finally {
        if (!deleted) {
          inFlightRef.current = false;
          setPending(null);
        }
      }
    };
    if (confirm) startMove(run);
    else void run();
  }

  const connectedMessageTool = messageToolFor(joinPrompt?.connected_tool ?? "");
  // The view opens no dialog for a held space or a reader, so neither is offered the message.
  const mayShowMessage =
    !closed && Boolean(navigation.permissions?.has("write_content"));

  const takenSlugs = useMemo(
    () =>
      new Set(
        (navigation.spaces ?? []).flatMap((entry) => {
          const slug = slugFromSpaceHref(entry.href);
          return slug ? [slug] : [];
        }),
      ),
    [navigation.spaces],
  );

  const generalRows: readonly SpaceSetting[] = [
    {
      id: "name",
      label: t("web.spaceManage.settingsClient.name"),
      value: space.name,
      saved: saved === "name",
      edit: {
        label: t("web.spaceManage.settingsClient.editName"),
        field: {
          kind: "text",
          label: t("web.spaceManage.settingsClient.spaceName"),
          initial: space.name,
          dir: "auto",
          maxLength: 100,
        },
        error: edit === "name" ? editError : undefined,
        pending: pending?.kind === "edit" && pending.id === "name",
        onSave: (value) => {
          void savePatch("edit:name", "name", "edit", {
            name: value,
            expected_name: space.name,
          });
          return undefined;
        },
      },
    },
    {
      id: "slug",
      label: t("web.spaceManage.settingsClient.address"),
      value: (
        <SpaceAddress
          address={formatSpaceAddress(webBase, namespace.slug, space.slug)}
        />
      ),
      hint: t("web.spaceManage.settingsClient.addressHint"),
      saved: saved === "slug",
      edit: {
        label: t("web.spaceManage.settingsClient.editAddress"),
        field: {
          kind: "text",
          label: t("web.spaceManage.settingsClient.address"),
          initial: space.slug,
          dir: "ltr",
          hint: t("web.spaceManage.settingsClient.addressHint"),
          validate: (value) =>
            value === ""
              ? undefined
              : validateSpaceSlug(
                  value,
                  takenSlugs,
                  spaceAddressMessages(t, namespace.name),
                  space.slug,
                ),
        },
        error: edit === "slug" ? editError : undefined,
        pending: pending?.kind === "edit" && pending.id === "slug",
        onSave: (value) => {
          void savePatch("edit:slug", "slug", "edit", { slug: value });
          return undefined;
        },
      },
    },
    {
      id: "about",
      label: t("web.spaceManage.settingsClient.about"),
      value:
        space.about ??
        (edit === "about" ? "" : t("web.spaceManage.settingsClient.addLine")),
      saved: saved === "about",
      edit: {
        label: t("web.spaceManage.settingsClient.editAbout"),
        field: {
          kind: "text",
          label: t("web.spaceManage.settingsClient.about"),
          initial: space.about ?? "",
          dir: "auto",
          hint: t("web.spaceManage.settingsClient.aboutHint"),
          maxLength: 120,
          optional: true,
        },
        error: edit === "about" ? editError : undefined,
        pending: pending?.kind === "edit" && pending.id === "about",
        onSave: (value) => {
          void savePatch("edit:about", "about", "edit", {
            about: value === "" ? null : value,
          });
          return undefined;
        },
      },
    },
  ];

  const agentRows: readonly SpaceSetting[] = [
    {
      id: "join",
      label: t("web.spaceManage.settingsClient.joinPrompt"),
      value: (
        <Disclosure>
          <DisclosureTrigger variant="inline">
            {t("web.spaceManage.settingsClient.showJoinPrompt")}
          </DisclosureTrigger>
          <DisclosurePanel>
            <div className={css.joinPromptBody}>
              <TextLines text={currentPrompt} />
            </div>
          </DisclosurePanel>
        </Disclosure>
      ),
      action: (
        <CopyButton
          key={currentPrompt}
          variant="ghost"
          size={phone ? "touch" : "page-action"}
          hideIcon
          text={currentPrompt}
          label={t("web.spaceManage.settingsClient.copyPrompt")}
          failedLabel={t("web.spaceManage.settingsClient.copyPrompt")}
          onResult={(result) => {
            if (currentPrompt !== latestPromptRef.current) return;
            if (result === "copied") {
              setManualCopy(undefined);
            } else {
              setManualAttempt((attempt) => attempt + 1);
              setManualCopy(currentPrompt);
            }
          }}
        />
      ),
    },
    {
      id: "tool",
      label: t("web.spaceManage.settingsClient.connectedTool"),
      value: joinPrompt?.connected_tool ? (
        <>
          <ToolName tool={joinPrompt.connected_tool}>
            {t("web.spaceManage.settingsClient.toolConnectedValue", {
              tool: toolLabelFor(t, joinPrompt.connected_tool),
            })}
          </ToolName>
          {connectedMessageTool && mayShowMessage && (
            <Button
              className={css.showMessage}
              variant="ghost"
              size={phone ? "touch" : "sm"}
              onClick={() => {
                void showMessage(connectedMessageTool);
              }}
            >
              {showMessageLabel(t, connectedMessageTool)}
            </Button>
          )}
        </>
      ) : (
        t("web.spaceManage.settingsClient.chooseTool")
      ),
      saved: saved === "tool",
      edit: {
        label: t("web.spaceManage.settingsClient.editConnectedTool"),
        field: {
          kind: "select",
          label: t("web.spaceManage.settingsClient.toolLabel"),
          initial:
            joinPrompt?.last_named_tool ?? joinPrompt?.connected_tool ?? "",
          initialChoice: (() => {
            const initial =
              joinPrompt?.last_named_tool ?? joinPrompt?.connected_tool;
            if (!initial) return undefined;
            const match = toolChoices.find(({ code }) => code === initial);
            return match
              ? {
                  value: match.code,
                  label: toolLabelFor(t, match.code),
                  tool: match.code,
                }
              : undefined;
          })(),
          choices: toolChoices
            .filter(({ code }) => code !== "gemini-cli")
            .map(({ code }) => ({
              value: code,
              label: toolLabelFor(t, code),
              tool: code,
            })),
          hint: t("web.spaceManage.settingsClient.toolHint"),
        },
        verb: t("web.spaceManage.settingsClient.connectTool"),
        error: edit === "tool" ? editError : undefined,
        pending: pending?.kind === "edit" && pending.id === "tool",
        onSave: (value) => {
          void submitToolChoice(value);
          return undefined;
        },
      },
    },
  ];

  const advanced: SpaceAdvancedSettings = {
    agentRole: {
      value: space.agentRole === "viewer" ? "Viewer" : "Contributor",
      defaultValue: "Contributor",
      saved: saved === "agent-role",
      error: edit === "agent-role" ? editError : undefined,
      pending: pending?.kind === "edit" && pending.id === "agent-role",
      onSave: (value) => {
        void savePatch("edit:agent-role", "agent-role", "edit", {
          agent_role: value === "Viewer" ? "viewer" : "contributor",
        });
        return undefined;
      },
      onReset: () => {
        void savePatch("reset:agent-role", "agent-role", "reset", {
          agent_role: "contributor",
        });
      },
    },
    ...(personal
      ? {}
      : {
          agentApproval: {
            value: space.agentOk ? "ok" : "join",
            defaultValue: "join",
            saved: saved === "agent-approval",
            error: edit === "agent-approval" ? editError : undefined,
            pending:
              pending?.kind === "edit" && pending.id === "agent-approval",
            onSave: (value) => {
              void savePatch("edit:agent-approval", "agent-approval", "edit", {
                agent_ok: value === "ok",
              });
              return undefined;
            },
            onReset: () => {
              void savePatch(
                "reset:agent-approval",
                "agent-approval",
                "reset",
                { agent_ok: false },
              );
            },
          },
        }),
    joinCode: joinPrompt
      ? {
          value: joinPrompt.join_code,
          onReissue: () => {
            if (!inFlightRef.current) {
              setManualCopy(undefined);
              setConfirmation({ kind: "code" });
            }
          },
        }
      : undefined,
  };

  const joiningBehavior = (role: JoiningRole) =>
    role === "admin"
      ? t("web.spaceManage.spaceSettings.behaviorAdmin")
      : role === "viewer"
        ? t("web.spaceManage.spaceSettings.behaviorViewer")
        : t("web.spaceManage.spaceSettings.behaviorContributor");
  const joiningRow: SpaceSetting = {
    id: "joining-role",
    label: t("web.spaceManage.settingsClient.peopleWhoJoin"),
    value: joiningBehavior(space.joiningRole),
    defaultValue: joiningBehavior("contributor"),
    saved: saved === "joining-role",
    reset: () => {
      void savePatch("reset:joining-role", "joining-role", "reset", {
        joining_role: "contributor",
      });
    },
    edit: {
      label: t("web.spaceManage.settingsClient.editJoiningRole"),
      field: {
        kind: "radio",
        label: t("web.spaceManage.settingsClient.peopleWhoJoin"),
        initial: space.joiningRole,
        choices: joiningRole.options.map((role) => ({
          value: role,
          label: joiningBehavior(role),
          description: spaceRoleName(t, role),
        })),
        hint: t("web.spaceManage.settingsClient.joiningRoleHint"),
      },
      error: edit === "joining-role" ? editError : undefined,
      pending: pending?.kind === "edit" && pending.id === "joining-role",
      onSave: (value) => {
        const role = joiningRole.safeParse(value);
        if (role.success)
          void savePatch("edit:joining-role", "joining-role", "edit", {
            joining_role: role.data,
          });
        return undefined;
      },
    },
  };

  const addersLabel = (adders: SpaceAdders) =>
    adders === "contributors"
      ? t("web.spaceManage.settingsClient.addersContributors")
      : t("web.spaceManage.settingsClient.addersLeads");
  const addersRow: SpaceSetting = {
    id: "adders",
    label: t("web.spaceManage.settingsClient.whoAddsPeople"),
    value: addersLabel(space.adders),
    defaultValue: addersLabel("leads"),
    saved: saved === "adders",
    reset: () => {
      void savePatch("reset:adders", "adders", "reset", { adders: "leads" });
    },
    edit: {
      label: t("web.spaceManage.settingsClient.editWhoAddsPeople"),
      title: t("web.spaceManage.settingsClient.whoAddsPeopleTitle", {
        space: space.name,
      }),
      field: {
        kind: "radio",
        label: t("web.spaceManage.settingsClient.whoAddsPeople"),
        initial: space.adders,
        choices: spaceAdders.options.map((adders) => ({
          value: adders,
          label: addersLabel(adders),
          description:
            adders === "contributors"
              ? t(
                  "web.spaceManage.settingsClient.addersContributorsDescription",
                )
              : t("web.spaceManage.settingsClient.addersLeadsDescription"),
        })),
        hint: t("web.spaceManage.settingsClient.addersHint"),
      },
      error: edit === "adders" ? editError : undefined,
      pending: pending?.kind === "edit" && pending.id === "adders",
      onSave: (value) => {
        const adders = spaceAdders.safeParse(value);
        if (adders.success)
          void savePatch("edit:adders", "adders", "edit", {
            adders: adders.data,
          });
        return undefined;
      },
    },
  };

  let viewConfirmation: SpaceSettingsConfirmation | undefined;
  if (confirmation?.kind === "archive" && mayArchive) {
    const { id, counts, error, changed } = confirmation;
    const shown = confirmation.confirmation;
    viewConfirmation = {
      kind: "danger",
      dialogKey: id,
      dialog: {
        tone: "danger",
        title: t("web.spaceManage.archive.confirmTitle", { space: space.name }),
        variant: "counted-effects",
        layout: "sectioned",
        description: archiveEffect(t),
        confirmLabel: t("web.spaceManage.archive.confirmLabel"),
        cancelLabel: t("web.spaceManage.archive.cancelLabel"),
        confirmLoading: pending?.kind === "archive" || undefined,
        confirmLoadingLabel: t("web.spaceManage.archive.confirmLoadingLabel"),
        finalFocus: () => archiveButton.current,
        onOpenChange: (open, details) => {
          if (open) return;
          if (inFlightRef.current || details.returnValue === "confirm") {
            details.cancel();
          }
          if (details.returnValue === "confirm") {
            void requestArchive({ id, confirmation: shown });
          }
        },
        sections: [
          {
            heading: t("web.spaceManage.archive.effectsHeading"),
            content: (
              <ul>
                <li>
                  {t("web.spaceManage.archive.agentsDisconnected", {
                    count: counts.agents_disconnected,
                  })}
                </li>
                <li>
                  {t("web.spaceManage.archive.tasksCanceled", {
                    count: counts.tasks_canceled,
                  })}
                </li>
                {counts.planned_tasks_returned > 0 && (
                  <li>
                    {t("web.spaceManage.archive.plannedTasksReturned", {
                      count: counts.planned_tasks_returned,
                    })}
                  </li>
                )}
                <li>
                  {t("web.spaceManage.archive.requestsWithdrawn", {
                    count: counts.requests_withdrawn,
                  })}
                </li>
                <li>
                  {t("web.spaceManage.archive.goalsFrozen", {
                    count: counts.goals_frozen,
                  })}
                </li>
                {!personal && <li>{t("web.spaceManage.archive.notified")}</li>}
              </ul>
            ),
          },
        ],
        notice:
          changed && !pending && !error ? <PreviewChangedNotice /> : undefined,
        children: error && (
          <Notice role="alert" tone="danger" variant="tinted">
            {error}
          </Notice>
        ),
      },
    };
  } else if (confirmation?.kind === "delete" && mayDelete) {
    const { id, counts, name, error } = confirmation;
    const instruction = t("web.spaceManage.settingsClient.deleteInstruction", {
      name: `\u2068${name}\u2069`,
    });
    viewConfirmation = {
      kind: "danger",
      dialogKey: id,
      dialog: {
        variant: "type-to-confirm",
        tone: "danger",
        title: t("web.spaceManage.settingsClient.deleteTitle", {
          name: `\u2068${name}\u2069`,
        }),
        description: t("web.spaceManage.settingsClient.deleteDescription"),
        confirmLabel: t("web.spaceManage.settingsClient.deleteConfirm"),
        blockedLabel: t("web.spaceManage.settingsClient.deleteConfirm"),
        cancelLabel: t("web.spaceManage.settingsClient.deleteCancel"),
        confirmationText: name,
        exactConfirmation: true,
        confirmationLabel: t("web.spaceManage.settingsClient.deleteNameLabel"),
        mismatchMessage: instruction,
        confirmationDescription: instruction,
        confirmLoading: pending?.kind === "delete" || undefined,
        confirmLoadingLabel: t("web.spaceManage.settingsClient.deleting"),
        finalFocus: () => deleteButton.current,
        onOpenChange: (open, details) => {
          if (open) return;
          if (inFlightRef.current || details.returnValue === "confirm") {
            details.cancel();
          }
          if (details.returnValue === "confirm") requestDeletion({ id, name });
        },
        consequences: (
          <>
            <ul>
              <li>
                {t("web.spaceManage.archive.goalsAndTasks", {
                  goals: counts.goals,
                  tasks: counts.tasks,
                })}
              </li>
              <li>
                {t("web.spaceManage.archive.knowledgeEntries", {
                  count: counts.knowledge_entries,
                })}
              </li>
              <li>
                {t("web.spaceManage.archive.files", { count: counts.files })}
              </li>
              <li>{t("web.spaceManage.settingsClient.deleteContext")}</li>
              <li>{t("web.spaceManage.settingsClient.deleteExports")}</li>
            </ul>
            {spaceExport.row && (
              <ExportRowFrame row={spaceExport.row} compact={phone} />
            )}
          </>
        ),
        children: error && (
          <Notice role="alert" tone="danger" variant="tinted">
            {error}
          </Notice>
        ),
      },
    };
  } else if (spaceExport.dialog) {
    viewConfirmation = {
      kind: "action",
      intent: spaceExport.dialog.intent,
      title: spaceExport.dialog.title,
      description: spaceExport.dialog.description,
      children: spaceExport.dialog.children,
      label: spaceExport.dialog.label,
      cancelLabel: spaceExport.dialog.cancelLabel,
      pending: spaceExport.dialog.pending,
      error: spaceExport.dialog.error,
      onConfirm: spaceExport.dialog.onConfirm,
    };
  } else if (confirmation?.kind === "code" && joinPrompt) {
    viewConfirmation = {
      kind: "action",
      title: t("web.spaceManage.settingsClient.newJoinCodeTitle"),
      description: t.rich(
        "web.spaceManage.settingsClient.newJoinCodeDescription",
        {
          space: space.name,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
        },
      ),
      label: t("web.spaceManage.settingsClient.newJoinCodeConfirm"),
      pending: pending?.kind === "code",
      error: confirmation.error,
      onConfirm: () => {
        void confirmRotateJoinCode();
      },
    };
  } else if (confirmation?.kind === "connect" && joinPrompt) {
    const { shown = false, view, prompt, wait } = confirmation;
    const connection =
      wait === "checking" ? "waiting" : (wait ?? ("ready" as const));
    const check = () => {
      void confirmConnect();
    };
    const waiting = (
      <WaitingStatus
        label={view.label}
        connection={connection}
        phone={phone}
        offline={false}
        onCheck={check}
      />
    );
    viewConfirmation = {
      kind: "action",
      title: t("web.spaceManage.settingsClient.connectTitle", {
        label: confirmation.label,
      }),
      description: undefined,
      children:
        view.kind === "message" ? (
          <ConnectMessage
            tool={view.id}
            space={space.name}
            message={view.message}
            byHand={view.byHand}
            shown={shown}
            status={waiting}
            phone={phone}
            offline={false}
            onCopied={onConnectCopy}
          />
        ) : view.kind === "chat" ? (
          <ClaudeConnect
            tool={view}
            prompt={prompt}
            server=""
            connection={connection}
            phone={phone}
            offline={false}
            navigation={navigation}
            onConnectStart={onConnectCopy}
            onAdmin={() => undefined}
            onCheck={check}
          />
        ) : (
          <>
            <AddressStep
              tool={view}
              phone={phone}
              offline={false}
              navigation={navigation}
              onConnectStart={onConnectCopy}
            />
            {waiting}
          </>
        ),
      // The dialog waits by itself, so only a shown message has a button.
      label: shown ? t("web.spaceManage.settingsClient.done") : undefined,
      cancelLabel: null,
      quiet: true,
      pending: pending?.kind === "connect",
      error: confirmation.error,
      onConfirm: () => {
        setConfirmation(undefined);
      },
    };
  } else if (confirmation?.kind === "visibility") {
    const { value } = confirmation;
    viewConfirmation = {
      kind: "visibility",
      value,
      title:
        value === "Open"
          ? t.rich("web.spaceManage.settingsClient.makeOpenTitle", {
              space: space.name,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            })
          : t.rich("web.spaceManage.settingsClient.makePrivateTitle", {
              space: space.name,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            }),
      description:
        value === "Open"
          ? t.rich("web.spaceManage.settingsClient.makeOpenDescription", {
              organization: namespace.name,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            })
          : t("web.spaceManage.settingsClient.makePrivateDescription"),
      children: (
        <p>{t("web.spaceManage.settingsClient.currentMembersKeepRoles")}</p>
      ),
      label:
        value === "Open"
          ? t("web.spaceManage.settingsClient.makeOpen")
          : t("web.spaceManage.settingsClient.makePrivate"),
      pending: pending?.kind === "edit" && pending.id === "visibility",
      error: confirmation.error,
      onConfirm: () => {
        void savePatch("edit:visibility", "visibility", "edit", {
          visibility: value === "Open" ? "open" : "private",
        });
      },
    };
  }

  const spaceHref = routePath("space", {
    namespace: namespace.slug,
    space: space.slug,
  });
  const viewNavigation: RouteNavigation =
    space.slug !== initialSpace.slug && navigation.spaces
      ? {
          ...navigation,
          spaces: navigation.spaces.map((entry) =>
            entry.id === space.id ? { ...entry, href: spaceHref } : entry,
          ),
        }
      : navigation;

  const exportRow: SpaceSetting | undefined = spaceExport.row;

  return (
    <>
      <SpaceSettingsView
        navigation={viewNavigation}
        webBase={webBase}
        namespace={namespace.slug}
        spaceId={space.id}
        spaceSlug={space.slug}
        organization={namespace.name}
        personal={personal}
        phone={phone}
        state="ready"
        held={space.held}
        pending={pending !== null}
        general={generalRows}
        access={
          space.visibility === null
            ? undefined
            : {
                visibility: space.visibility === "private" ? "Private" : "Open",
                saved: saved === "visibility",
                pending:
                  pending?.kind === "edit" && pending.id === "visibility",
                error: edit === "visibility" ? editError : undefined,
                onSave: (value) => {
                  if (
                    (value === "Private") ===
                    (space.visibility === "private")
                  ) {
                    setSaved("visibility");
                    setEdit(undefined);
                  } else {
                    setConfirmation({ kind: "visibility", value });
                  }
                  return undefined;
                },
                rows: [addersRow, joiningRow],
              }
        }
        visibilityConfirmNotice={visibilityConfirmNotice}
        agents={!archived && joinPrompt ? agentRows : []}
        danger={[
          ...(exportRow ? [exportRow] : []),
          ...(!archived
            ? [
                {
                  id: "archive",
                  label: t("web.spaceManage.archive.rowLabel"),
                  value: archiveEffect(t),
                  action: mayArchive ? (
                    <Button
                      ref={archiveButton}
                      variant={phone ? "ghost" : "secondary"}
                      size={phone ? "touch" : "md"}
                      loading={pending?.kind === "archive-preview"}
                      onClick={() => {
                        void requestArchive();
                      }}
                    >
                      {t("web.spaceManage.archive.button")}
                    </Button>
                  ) : undefined,
                },
              ]
            : []),
          {
            id: "delete",
            label: t("web.spaceManage.settingsClient.delete"),
            value: archived
              ? t("web.spaceManage.settingsClient.deleteRowArchived")
              : t("web.spaceManage.settingsClient.deleteRowActive"),
            action: mayDelete ? (
              <Button
                ref={deleteButton}
                variant={phone ? "ghost" : "secondary"}
                size={phone ? "touch" : "md"}
                loading={pending?.kind === "delete-preview"}
                onClick={() => {
                  requestDeletion();
                }}
              >
                {t("web.spaceManage.settingsClient.deleteButton")}
              </Button>
            ) : undefined,
          },
        ]}
        advanced={advanced}
        advancedOpen={advancedOpen}
        onAdvanced={setAdvancedOpen}
        edit={edit}
        onEdit={beginEdit}
        confirmation={viewConfirmation}
        onCloseConfirmation={() => {
          if (inFlightRef.current) return;
          if (confirmation?.kind === "export") {
            closeExportConfirmation();
            return;
          }
          returnToDeleteRef.current = undefined;
          archiveConfirmationRef.current.open = false;
          deleteConfirmationRef.current.open = false;
          idempotencyKeysRef.current.delete("rotate-join-code");
          setConfirmation(undefined);
        }}
        receipt={receipt}
        refusal={refusal}
        archive={archived ? {} : undefined}
        spaceBanner={
          filled(spaceBanner) ? (
            spaceBanner
          ) : space.held && space.hold ? (
            <Banner
              tone="neutral"
              title={space.hold.sentence}
              titleElement="span"
            />
          ) : undefined
        }
        spaceAdvancedSettings={spaceAdvancedSettings}
      />
      {!confirmation &&
        manualCopy !== undefined &&
        manualCopy === currentPrompt && (
          <ActionDialog
            title={t("web.spaceManage.settingsClient.copyJoinPrompt")}
            backLabel={t("web.spaceManage.spaceSettings.backToSpaceSettings")}
            phone={false}
            onClose={() => {
              setManualCopy(undefined);
            }}
          >
            <ManualCopy
              key={manualAttempt}
              value={manualCopy}
              label={t("web.spaceManage.settingsClient.manualPromptLabel")}
            />
          </ActionDialog>
        )}
    </>
  );
}
