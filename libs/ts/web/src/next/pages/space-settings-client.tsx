"use client";

import { useLocale, useTranslations } from "#translator";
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
import { formats } from "@lorebay/ui/format";
import { Notice } from "@lorebay/ui/notice";
import { Download } from "lucide-react";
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
import {
  dropResume,
  freshSignInUrl,
  pruneResumes,
  readResume,
  saveResume,
  stripResumeParam,
} from "../../shell/resume";
import { withPageQuery } from "../../routes/web-address";
import {
  connectionMissingKey,
  newIdempotencyKey,
  refusalText,
} from "../../shell/action-result";
import { filled } from "../../slots";
import { joinTool } from "./join-tools";
import { TextLines } from "../../views/agents/join-prompt/connect-steps";
import {
  ConnectMessage,
  messageWords,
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
import {
  SpaceAddress,
  SpaceExportProgress,
  SpaceSettingsView,
  ToolName,
  type SpaceAdvancedSettings,
  type SpaceSetting,
  type SpaceSettingsConfirmation,
} from "../../views/spaces/spaces/space-settings/space-settings-view";
import {
  readSpaceExportAction,
  readSpaceExportByScopeAction,
  startSpaceExportAction,
} from "../actions/space-exports";
import {
  archiveSpaceAction,
  changeSpaceAction,
  deleteSpaceAction,
  restoreSpaceAction,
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
  readonly archivedBy: string | null;
  readonly archivedAt: string | null;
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
  | { readonly kind: "restore" }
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

function exportDownloadHref(
  webBase: string,
  exportId: string,
  namespaceId: string,
  spaceId: string,
): string {
  const url = new URL(
    webBase.replace(/\/+$/u, "") +
      `/web/exports/${encodeURIComponent(exportId)}`,
  );
  url.searchParams.set("namespace", namespaceId);
  url.searchParams.set("space", spaceId);
  return `${url.pathname}${url.search}`;
}

type FreshResumeEntry = {
  readonly action: "startSpaceExport";
  readonly args: { readonly namespace: string; readonly space: string };
  readonly key: string;
  readonly personId: string;
  readonly made: number;
};

function readFreshResume(
  resumeKey: string,
  namespaceId: string,
  spaceId: string,
  nowMs: number,
): FreshResumeEntry | null {
  return readResume(
    resumeKey,
    (raw, expectedKey): raw is FreshResumeEntry => {
      if (typeof raw !== "object" || raw === null) return false;
      const parsed = raw as Partial<FreshResumeEntry>;
      return (
        parsed.action === "startSpaceExport" &&
        parsed.key === expectedKey &&
        parsed.args?.namespace === namespaceId &&
        parsed.args.space === spaceId &&
        typeof parsed.personId === "string" &&
        typeof parsed.made === "number"
      );
    },
    nowMs,
  );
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
  const locale = useLocale();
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
  const [spaceExport, setSpaceExport] = useState<ExportRecord | null>(
    initialExport,
  );
  const [exportConflict, setExportConflict] = useState<string | undefined>();
  const [exportError, setExportError] = useState<string | undefined>();
  const [prevInitialExport, setPrevInitialExport] = useState(initialExport);
  if (initialExport !== prevInitialExport) {
    setPrevInitialExport(initialExport);
    setSpaceExport(initialExport);
    setExportConflict(undefined);
    setExportError(undefined);
  }
  const [exportPollError, setExportPollError] = useState(false);
  const [exportPollTick, setExportPollTick] = useState(0);
  const [now, setNow] = useState(readAt);

  const inFlightRef = useRef(false);
  const archiveConfirmationRef = useRef({ id: 0, open: false });
  const archiveButton = useRef<HTMLButtonElement>(null);
  const resumedRef = useRef(false);
  const deleteConfirmationRef = useRef({ id: 0, open: false });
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
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    const key = keyForWrite(slot, {
      namespace: namespace.id,
      space: space.id,
      ...patch,
    });
    setPending({ kind: mode, id: rowId });
    if (mode === "edit") {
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
        } else if (mode === "edit") {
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
        archivedBy:
          updated.archived_by === undefined
            ? space.archivedBy
            : updated.archived_by,
        archivedAt:
          updated.archived_at === undefined
            ? space.archivedAt
            : updated.archived_at,
        agentOk: updated.agent_ok ?? space.agentOk,
        agentRole:
          updated.agent_role === "viewer"
            ? "viewer"
            : updated.agent_role === "contributor"
              ? "contributor"
              : space.agentRole,
      });
      if (mode === "edit") {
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
            released: navigation.released,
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
          released: navigation.released,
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

  const archived = space.state === "archived";
  const isOwner = space.role === "owner";
  const mayArchive = !archived && isOwner;
  const mayRestore = archived && !space.held && isOwner;
  const mayDelete = archived && isOwner;
  const runningExportId =
    isOwner && spaceExport?.state === "running" ? spaceExport.id : undefined;

  useEffect(() => {
    if (!runningExportId) return;
    let cancelled = false;
    const timer = window.setTimeout(
      () => {
        void networkResult(() =>
          readSpaceExportAction({
            namespace: namespace.id,
            exportId: runningExportId,
          }),
        ).then((result) => {
          if (cancelled) return;
          if (result.ok) {
            setNow(Date.now());
            setExportPollError(false);
            setSpaceExport(result.value);
            if (result.value.state === "running") {
              setExportPollTick((tick) => tick + 1);
            }
          } else if (
            result.code === "not_found.generic" ||
            result.code === "export.not_starter"
          ) {
            setExportPollError(false);
            setSpaceExport(null);
          } else {
            setExportPollError(true);
            setExportPollTick((tick) => tick + 1);
          }
        });
      },
      exportPollError ? 5000 : 2000,
    );
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [runningExportId, namespace.id, exportPollTick, exportPollError]);

  async function startExport(resume?: FreshResumeEntry) {
    if (!isOwner || inFlightRef.current) return;
    inFlightRef.current = true;
    const slot = "export";
    const signaturePayload = {
      namespace: namespace.id,
      space: space.id,
    };
    const key = resume ? resume.key : keyForWrite(slot, signaturePayload);
    if (resume) {
      idempotencyKeysRef.current.set(slot, {
        signature: JSON.stringify(signaturePayload),
        key: resume.key,
      });
    }
    setPending({ kind: "export" });
    setExportError(undefined);
    setConfirmation((current) =>
      current?.kind === "export" ? { ...current, error: undefined } : current,
    );
    let navigating = false;
    try {
      const result = await networkResult(() =>
        startSpaceExportAction({
          namespace: namespace.id,
          space: space.id,
          idempotencyKey: key,
          ...(resume && { expectedPersonId: resume.personId }),
        }),
      );
      if (resume) {
        if (!result.ok && result.messageKey === connectionMissingKey) {
          setExportError(
            refusalText(t, result) ??
              t("web.spaceManage.spaceExport.unavailable", {
                brand: t("brand"),
              }),
          );
          return;
        }
        dropResume(resume.key);
        stripResumeParam();
      } else if (result.ok || result.messageKey !== connectionMissingKey) {
        dropResume(key);
        stripResumeParam();
      }
      clearKeyAfterResult(slot, result.ok, result.ok ? undefined : result.code);
      if (!result.ok) {
        if (
          !resume &&
          result.code === "session.fresh_sign_in_required" &&
          "key" in result &&
          result.key &&
          "personId" in result &&
          result.personId
        ) {
          const entry: FreshResumeEntry = {
            action: "startSpaceExport",
            args: { namespace: namespace.id, space: space.id },
            key: result.key,
            personId: result.personId,
            made: Date.now(),
          };
          const saved = saveResume(entry);
          if (saved) {
            navigating = true;
            window.location.assign(
              freshSignInUrl(webBase, {
                resumeKey: result.key,
                purpose: "export",
              }),
            );
            return;
          }
        }
        if (result.code === "export.running") {
          const own = await networkResult(() =>
            readSpaceExportByScopeAction({
              namespace: namespace.id,
              space: space.id,
            }),
          );
          setNow(Date.now());
          if (own.ok) {
            const unchangedReady =
              spaceExport?.state === "ready" &&
              own.value.state === "ready" &&
              own.value.id === spaceExport.id;
            setSpaceExport(own.value);
            setExportPollError(false);
            if (
              !unchangedReady &&
              (own.value.state === "running" || own.value.state === "ready")
            ) {
              setExportConflict(undefined);
              setExportError(undefined);
              setConfirmation(undefined);
              return;
            }
          } else if (
            own.code === "not_found.generic" ||
            own.code === "export.not_starter"
          ) {
            setExportPollError(false);
            setSpaceExport(null);
          }
          setExportConflict(
            refusalText(t, result) ??
              t("web.spaceManage.spaceExport.conflictFallback"),
          );
          setConfirmation(undefined);
          return;
        }
        const detail =
          refusalText(t, result) ??
          t("web.spaceManage.spaceExport.unavailable", { brand: t("brand") });
        if (resume) {
          setExportError(detail);
          setConfirmation(undefined);
        } else {
          setConfirmation((current) =>
            current?.kind === "export"
              ? { ...current, error: detail }
              : current,
          );
        }
        return;
      }
      setNow(Date.now());
      setExportConflict(undefined);
      setExportError(undefined);
      setExportPollError(false);
      setSpaceExport(result.value);
      setConfirmation(undefined);
    } finally {
      if (!navigating) {
        inFlightRef.current = false;
        setPending(null);
      }
    }
  }

  const startExportRef = useRef(startExport);
  useEffect(() => {
    startExportRef.current = startExport;
  });

  useEffect(() => {
    if (resumedRef.current) return;
    resumedRef.current = true;
    const nowMs = Date.now();
    pruneResumes(nowMs);
    const resumeKey = new URLSearchParams(window.location.search).get("resume");
    if (!resumeKey) return;
    const entry = readFreshResume(resumeKey, namespace.id, space.id, nowMs);
    if (!entry || !isOwner) {
      dropResume(resumeKey);
      stripResumeParam();
      return;
    }
    void startExportRef.current(entry);
  }, [isOwner, namespace.id, space.id]);

  async function requestArchive(confirmed?: { id: number }) {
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
        const id = archiveConfirmationRef.current.id + 1;
        archiveConfirmationRef.current = { id, open: true };
        setConfirmation({
          kind: "archive",
          id,
          counts: result.value.counts,
        });
      } else {
        archiveConfirmationRef.current.open = false;
        const updated = result.value.space;
        setSpace((current) => ({
          ...current,
          state: updated.state ?? "archived",
          archivedBy:
            updated.archived_by === undefined
              ? current.archivedBy
              : updated.archived_by,
          archivedAt:
            updated.archived_at === undefined
              ? current.archivedAt
              : updated.archived_at,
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

  async function requestRestore() {
    if (!mayRestore || inFlightRef.current) return;
    inFlightRef.current = true;
    const slot = "restore";
    setPending({ kind: slot });
    setRefusal(undefined);
    setReceipt(undefined);
    const payload = {
      namespace: namespace.id,
      space: space.id,
    };
    try {
      const result = await networkResult(() =>
        restoreSpaceAction({
          ...payload,
          idempotencyKey: keyForWrite(slot, payload),
        }),
      );
      clearKeyAfterResult(slot, result.ok, result.ok ? undefined : result.code);
      if (!result.ok) {
        setRefusal(
          refusalText(t, result) ??
            t("web.spaceManage.settingsClient.unavailable", {
              brand: t("brand"),
            }),
        );
        return;
      }
      const updated = result.value;
      setSpace((current) => ({
        ...current,
        state: updated.state ?? "active",
        archivedBy: null,
        archivedAt: null,
      }));
      setReceipt(
        t("web.spaceManage.archive.restoredReceipt", { space: updated.name }),
      );
      router.refresh();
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
    !space.held && Boolean(navigation.permissions?.has("write_content"));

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
          size="page-action"
          hideIcon
          text={currentPrompt}
          failedLabel={t("web.spaceManage.settingsClient.copy")}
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
              {messageWords[connectedMessageTool].showMessage}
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
          choices: toolChoices.map(({ code }) => ({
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

  const peopleRoleLabel = spaceRoleName(t, space.joiningRole);
  const joiningRow: SpaceSetting = {
    id: "joining-role",
    label: t("web.spaceManage.settingsClient.peopleWhoJoin"),
    value: peopleRoleLabel,
    defaultValue: spaceRoleName(t, "contributor"),
    saved: saved === "joining-role",
    reset: () => {
      void savePatch("reset:joining-role", "joining-role", "reset", {
        joining_role: "contributor",
      });
    },
    edit: {
      label: t("web.spaceManage.settingsClient.editJoiningRole"),
      field: {
        kind: "select",
        label: t("web.spaceManage.settingsClient.peopleWhoJoin"),
        initial: space.joiningRole,
        choices: joiningRole.options.map((role) => ({
          value: role,
          label: spaceRoleName(t, role),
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
      field: {
        kind: "select",
        label: t("web.spaceManage.settingsClient.whoAddsPeople"),
        initial: space.adders,
        choices: spaceAdders.options.map((adders) => ({
          value: adders,
          label: addersLabel(adders),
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

  const exportExpired =
    spaceExport?.state === "ready" &&
    spaceExport.expires_at !== null &&
    Date.parse(spaceExport.expires_at) <= now;
  const exportReady =
    isOwner && spaceExport?.state === "ready" && !exportExpired;

  let viewConfirmation: SpaceSettingsConfirmation | undefined;
  if (confirmation?.kind === "archive" && mayArchive) {
    const { id, counts, error } = confirmation;
    viewConfirmation = {
      kind: "danger",
      dialogKey: id,
      dialog: {
        tone: "danger",
        title: t("web.spaceManage.archive.confirmTitle", { space: space.name }),
        description: personal
          ? t("web.spaceManage.archive.descriptionPersonal")
          : t("web.spaceManage.archive.descriptionOrg"),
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
            void requestArchive({ id });
          }
        },
        consequences: (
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
          </ul>
        ),
        children: error && (
          <Notice role="alert" tone="danger" variant="tinted">
            {error}
          </Notice>
        ),
      },
    };
  } else if (confirmation?.kind === "export" && isOwner) {
    viewConfirmation = {
      kind: "action",
      intent: "export",
      title: t("web.spaceManage.spaceExport.dialogTitle", { name: space.name }),
      description: t("web.spaceManage.spaceExport.dialogDescription"),
      children: exportReady ? (
        <>
          <p>{t("web.spaceManage.spaceExport.dialogNote")}</p>
          <p>{t("web.spaceManage.spaceExport.dialogReplaceNote")}</p>
        </>
      ) : (
        <p>{t("web.spaceManage.spaceExport.dialogNote")}</p>
      ),
      label: t("web.spaceManage.spaceExport.dialogConfirm"),
      cancelLabel: t("web.spaceManage.spaceExport.dialogCancel"),
      pending: pending?.kind === "export",
      error: confirmation.error,
      onConfirm: () => {
        void startExport();
      },
    };
  } else if (confirmation?.kind === "code" && joinPrompt) {
    viewConfirmation = {
      kind: "action",
      title: t("web.spaceManage.settingsClient.newJoinCodeTitle"),
      description: t.rich(
        "web.spaceManage.settingsClient.newJoinCodeDescription",
        {
          space: space.name,
          code: joinPrompt.join_code,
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

  let exportRow: SpaceSetting | undefined;
  if (isOwner) {
    const editing = edit !== undefined;
    const startActionFor = (variant: "secondary" | "ghost") => (
      <Button
        variant={variant}
        size="page-action"
        onClick={() => {
          if (!inFlightRef.current) {
            setConfirmation({ kind: "export" });
          }
        }}
      >
        {t("web.spaceManage.spaceExport.action")}
      </Button>
    );
    const startAction = startActionFor("secondary");
    if (exportReady) {
      const fmt = formats(locale, timeZone);
      const size =
        spaceExport.size !== null ? fmt.size(spaceExport.size) : undefined;
      const expires =
        spaceExport.expires_at !== null
          ? `${fmt.date(spaceExport.expires_at, now)}, ${fmt.time(spaceExport.expires_at)}`
          : undefined;
      const value =
        size && expires
          ? t("web.spaceManage.spaceExport.readyWithSizeUntil", {
              size,
              expires,
            })
          : size
            ? t("web.spaceManage.spaceExport.readyWithSize", { size })
            : expires
              ? t("web.spaceManage.spaceExport.readyUntil", { expires })
              : t("web.spaceManage.spaceExport.ready");
      const readyHint = t("web.spaceManage.spaceExport.readyHint");
      const readyRefusal = exportError ? (
        <bdi>{exportError}</bdi>
      ) : exportConflict ? (
        <>
          <bdi>{exportConflict}</bdi>{" "}
          {t("web.spaceManage.spaceExport.conflictHint")}
        </>
      ) : undefined;
      exportRow = {
        id: "export",
        label: t("web.spaceManage.spaceExport.label"),
        value,
        hint: readyRefusal ? (
          <div className={css.exportHints}>
            <p>{readyHint}</p>
            <Notice
              role="alert"
              tone={exportError ? "danger" : "warning"}
              variant="tinted"
            >
              {readyRefusal}
            </Notice>
          </div>
        ) : (
          readyHint
        ),
        action: (
          <>
            {startActionFor(editing ? "ghost" : "secondary")}
            <Button
              variant={editing ? "secondary" : "primary"}
              size="page-action"
              leadingIcon={Download}
              render={
                <a
                  href={exportDownloadHref(
                    webBase,
                    spaceExport.id,
                    namespace.id,
                    space.id,
                  )}
                />
              }
            >
              {t("web.spaceManage.spaceExport.download")}
            </Button>
          </>
        ),
      };
    } else if (exportError) {
      exportRow = {
        id: "export",
        label: t("web.spaceManage.spaceExport.label"),
        value: <bdi>{exportError}</bdi>,
        action: startAction,
      };
    } else if (exportConflict) {
      exportRow = {
        id: "export",
        label: t("web.spaceManage.spaceExport.label"),
        value: <bdi>{exportConflict}</bdi>,
        hint: t("web.spaceManage.spaceExport.conflictHint"),
        action: startAction,
      };
    } else if (spaceExport?.state === "running") {
      const progress = spaceExport.progress;
      const counted = progress !== null && progress.total > 0;
      const progressText = counted
        ? t("web.spaceManage.spaceExport.runningProgress", {
            done: progress.done,
            total: progress.total,
          })
        : t("web.spaceManage.spaceExport.running");
      exportRow = {
        id: "export",
        label: t("web.spaceManage.spaceExport.label"),
        value: (
          <SpaceExportProgress
            done={progress?.done}
            total={progress?.total}
            label={progressText}
            meterLabel={t("web.spaceManage.spaceExport.progressLabel")}
          />
        ),
        hint: exportPollError
          ? t("web.spaceManage.spaceExport.refreshError")
          : t("web.spaceManage.spaceExport.runningHint"),
      };
    } else if (exportExpired) {
      exportRow = {
        id: "export",
        label: t("web.spaceManage.spaceExport.label"),
        value: t("web.spaceManage.spaceExport.expired"),
        hint: t("web.spaceManage.spaceExport.expiredHint"),
        action: startAction,
      };
    } else if (spaceExport?.state === "failed") {
      exportRow = {
        id: "export",
        label: t("web.spaceManage.spaceExport.label"),
        value: t("web.spaceManage.spaceExport.failed"),
        hint: t("web.spaceManage.spaceExport.failedHint"),
        action: startAction,
      };
    } else if (spaceExport?.state === "voided") {
      exportRow = {
        id: "export",
        label: t("web.spaceManage.spaceExport.label"),
        value: t("web.spaceManage.spaceExport.voided"),
        hint: t("web.spaceManage.spaceExport.voidedHint"),
        action: startAction,
      };
    } else {
      exportRow = {
        id: "export",
        label: t("web.spaceManage.spaceExport.label"),
        value: t("web.spaceManage.spaceExport.idle"),
        action: startAction,
      };
    }
  }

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
                rows: [joiningRow, addersRow],
              }
        }
        visibilityConfirmNotice={visibilityConfirmNotice}
        agents={joinPrompt ? agentRows : []}
        danger={[
          ...(exportRow ? [exportRow] : []),
          ...(!archived
            ? [
                {
                  id: "archive",
                  label: t("web.spaceManage.archive.rowLabel"),
                  value: t("web.spaceManage.archive.rowValue"),
                  action: mayArchive ? (
                    <Button
                      ref={archiveButton}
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
          archiveConfirmationRef.current.open = false;
          deleteConfirmationRef.current.open = false;
          idempotencyKeysRef.current.delete("rotate-join-code");
          idempotencyKeysRef.current.delete("export");
          setConfirmation(undefined);
        }}
        receipt={receipt}
        refusal={refusal}
        archive={
          archived
            ? {
                byline: (
                  <>
                    {space.archivedBy
                      ? t.rich("web.spaceManage.settingsClient.archivedBy", {
                          by: space.archivedBy,
                          bdi: (chunks) => <bdi>{chunks}</bdi>,
                        })
                      : t("web.spaceManage.settingsClient.archived")}
                    {space.archivedAt && (
                      <>
                        {" "}
                        ·{" "}
                        <time dateTime={space.archivedAt}>
                          {formats(locale, timeZone).date(
                            space.archivedAt,
                            readAt,
                          )}
                        </time>
                      </>
                    )}
                  </>
                ),
                restore:
                  mayRestore && pending?.kind !== "restore"
                    ? () => {
                        void requestRestore();
                      }
                    : undefined,
              }
            : undefined
        }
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
