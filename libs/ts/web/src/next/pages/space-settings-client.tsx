"use client";

import { useLocale, useTranslations } from "#translator";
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
import { viewRole } from "./space-members-data";

const addersLabels = {
  leads: "Owners and Admins",
  contributors: "Contributors too",
} as const;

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
  readonly spaceBanner?: ReactNode;
  readonly visibilityConfirmNotice?: ReactNode;
  readonly spaceAdvancedSettings?: ReactNode;
}

const toolChoices: readonly { code: JoinPromptTool; label: string }[] = [
  { code: "claude-code", label: "Claude Code" },
  { code: "claude-app", label: "Claude" },
  { code: "codex", label: "Codex" },
  { code: "cursor", label: "Cursor" },
  { code: "copilot-cli", label: "Copilot CLI" },
  { code: "gemini-cli", label: "Gemini CLI" },
  { code: "antigravity", label: "Antigravity" },
  { code: "other", label: "Other compatible tool" },
];

const unavailableMessage =
  "Lorebay couldn’t get the result of this change. Try again.";
const joinPromptReadError =
  "Lorebay couldn’t check that tool right now. Try again.";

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
      readonly status?: string;
      readonly error?: string;
    };

function messageToolFor(code: string): MessageToolId | undefined {
  return code === "claude-code" || code === "codex" || code === "antigravity"
    ? code
    : undefined;
}

function toolLabelFor(code: string): string {
  return toolChoices.find((choice) => choice.code === code)?.label ?? code;
}

function toolCodeFor(label: string): JoinPromptTool | undefined {
  return toolChoices.find((choice) => choice.label === label)?.code;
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

const freshResumePrefix = "lorebay:fresh-resume:";
const freshResumeMaxAgeMs = 10 * 60 * 1000;

type FreshResumeEntry = {
  readonly action: "startSpaceExport";
  readonly args: { readonly namespace: string; readonly space: string };
  readonly key: string;
  readonly personId: string;
  readonly made: number;
};

function pruneFreshResumes(nowMs: number) {
  try {
    const expired: string[] = [];
    for (let i = 0; i < window.sessionStorage.length; i += 1) {
      const storageKey = window.sessionStorage.key(i);
      if (!storageKey?.startsWith(freshResumePrefix)) continue;
      const raw = window.sessionStorage.getItem(storageKey);
      const parsed = raw
        ? (JSON.parse(raw) as Partial<FreshResumeEntry>)
        : null;
      if (
        !parsed ||
        typeof parsed.made !== "number" ||
        nowMs - parsed.made >= freshResumeMaxAgeMs
      ) {
        expired.push(storageKey);
      }
    }
    for (const key of expired) window.sessionStorage.removeItem(key);
  } catch {
    // Ignore storage failures.
  }
}

function saveFreshResume(entry: FreshResumeEntry): boolean {
  try {
    window.sessionStorage.setItem(
      freshResumePrefix + entry.key,
      JSON.stringify(entry),
    );
    return true;
  } catch {
    return false;
  }
}

function readFreshResume(
  resumeKey: string,
  namespaceId: string,
  spaceId: string,
  nowMs: number,
): FreshResumeEntry | null {
  try {
    const raw = window.sessionStorage.getItem(freshResumePrefix + resumeKey);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<FreshResumeEntry>;
    if (
      parsed.action !== "startSpaceExport" ||
      parsed.key !== resumeKey ||
      parsed.args?.namespace !== namespaceId ||
      parsed.args.space !== spaceId ||
      typeof parsed.personId !== "string" ||
      typeof parsed.made !== "number" ||
      nowMs - parsed.made >= freshResumeMaxAgeMs
    ) {
      window.sessionStorage.removeItem(freshResumePrefix + resumeKey);
      return null;
    }
    return parsed as FreshResumeEntry;
  } catch {
    try {
      window.sessionStorage.removeItem(freshResumePrefix + resumeKey);
    } catch {
      // Ignore storage failures.
    }
    return null;
  }
}

function dropFreshResume(resumeKey: string) {
  try {
    window.sessionStorage.removeItem(freshResumePrefix + resumeKey);
  } catch {
    // Ignore storage failures.
  }
}

function stripResumeParam() {
  const url = new URL(window.location.href);
  if (!url.searchParams.has("resume")) return;
  url.searchParams.delete("resume");
  window.history.replaceState(
    null,
    "",
    `${url.pathname}${url.search}${url.hash}`,
  );
}

function freshSignInUrl(webBase: string, key: string): string {
  const returnUrl = new URL(window.location.href);
  returnUrl.searchParams.set("resume", key);
  const signIn = new URL(webBase.replace(/\/+$/u, "") + routePath("sign_in"));
  signIn.searchParams.set("fresh", "1");
  signIn.searchParams.set("for", "export");
  signIn.searchParams.set("next", `${returnUrl.pathname}${returnUrl.search}`);
  return signIn.href;
}

function joinPromptEndpoint(
  webBase: string,
  namespaceSlug: string,
  spaceId: string,
  tool: JoinPromptTool,
): string {
  const url = new URL(webBase.replace(/\/+$/u, "") + "/web/join-prompt");
  url.searchParams.set("namespace", namespaceSlug);
  // A slug can be renamed and then taken by another space; the ID stays this one.
  url.searchParams.set("space", spaceId);
  url.searchParams.set("tool", tool);
  url.searchParams.set("connect_step", "true");
  return url.toString();
}

async function fetchJoinPrompt(
  webBase: string,
  namespaceSlug: string,
  spaceId: string,
  tool: JoinPromptTool,
): Promise<
  | { readonly ok: true; readonly answer: JoinPromptAnswer }
  | { readonly ok: false; readonly reload?: boolean; readonly detail: string }
> {
  try {
    const response = await fetch(
      joinPromptEndpoint(webBase, namespaceSlug, spaceId, tool),
      { cache: "no-store" },
    );
    if (response.status === 401) {
      return {
        ok: false,
        reload: true,
        detail: "Sign in again to check this tool.",
      };
    }
    if (!response.ok) {
      const body = (await response.json().catch(() => null)) as {
        detail?: string;
      } | null;
      return {
        ok: false,
        detail:
          typeof body?.detail === "string" ? body.detail : joinPromptReadError,
      };
    }
    const parsed = joinPromptAnswer.safeParse(await response.json());
    if (!parsed.success || parsed.data.space.id !== spaceId) {
      return { ok: false, detail: joinPromptReadError };
    }
    return { ok: true, answer: parsed.data };
  } catch {
    return { ok: false, detail: joinPromptReadError };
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
      namespace: namespace.slug,
      space: space.slug,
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
          namespace: namespace.slug,
          space: space.slug,
          ...patch,
          idempotencyKey: key,
        }),
      );
      if (!result.ok) {
        clearKeyAfterResult(slot, false, result.code);
        const detail = result.detail ?? unavailableMessage;
        if (result.code === "space.name_changed") {
          setEdit(undefined);
          setEditError(undefined);
          setSaved(undefined);
          setRefusal(result.detail ?? t("web.spaces.settings.nameChanged"));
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

  async function submitToolChoice(label: string) {
    if (!joinPrompt || inFlightRef.current) return;
    const code = toolCodeFor(label);
    if (!code) return;
    inFlightRef.current = true;
    setPending({ kind: "edit", id: "tool" });
    setEditError(undefined);
    setRefusal(undefined);
    setReceipt(undefined);

    try {
      const result = await fetchJoinPrompt(
        webBase,
        namespace.slug,
        space.id,
        code,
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
      latestPromptRef.current = next.prompt;
      setJoinPrompt(
        (current) =>
          current && {
            ...next,
            connected_tool: next.connected_tool ?? current.connected_tool,
          },
      );
      setManualCopy(undefined);
      setEdit(undefined);
      setEditError(undefined);
      if (next.connected_tool) {
        const connectedLabel = toolLabelFor(next.connected_tool);
        setReceipt(`${connectedLabel} is connected.`);
        setRefusal(undefined);
        setSaved(undefined);
      } else if (next.connect_step !== null) {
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

  async function showMessage(tool: MessageToolId) {
    if (inFlightRef.current) return;
    inFlightRef.current = true;
    setRefusal(undefined);
    try {
      const result = await fetchJoinPrompt(
        webBase,
        namespace.slug,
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
        label: toolLabelFor(tool),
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
    setConfirmation((current) =>
      current?.kind === "connect"
        ? { ...current, status: undefined, error: undefined }
        : current,
    );

    try {
      const result = await fetchJoinPrompt(
        webBase,
        namespace.slug,
        space.id,
        confirmation.tool,
      );
      if (!result.ok) {
        if (result.reload) {
          window.location.reload();
          return;
        }
        setConfirmation((current) =>
          current?.kind === "connect"
            ? { ...current, error: result.detail }
            : current,
        );
        return;
      }
      const next = result.answer;
      latestPromptRef.current = next.prompt;
      setJoinPrompt(
        (current) =>
          current && {
            ...next,
            connected_tool: next.connected_tool ?? current.connected_tool,
          },
      );
      setManualCopy(undefined);
      if (next.connected_tool) {
        const connectedLabel = toolLabelFor(next.connected_tool);
        setConfirmation(undefined);
        setReceipt(`${connectedLabel} is connected.`);
        setRefusal(undefined);
        setSaved(undefined);
      } else {
        const status = `${confirmation.label} hasn’t connected yet.`;
        setConfirmation((current) =>
          current?.kind === "connect" ? { ...current, status } : current,
        );
      }
    } finally {
      inFlightRef.current = false;
      setPending(null);
    }
  }

  async function confirmRotateJoinCode() {
    if (!joinPrompt || inFlightRef.current || confirmation?.kind !== "code")
      return;
    inFlightRef.current = true;
    const slot = "rotate-join-code";
    const key = keyForWrite(slot, {
      namespace: namespace.slug,
      space: space.slug,
    });
    setPending({ kind: "code" });
    setConfirmation((current) =>
      current?.kind === "code" ? { ...current, error: undefined } : current,
    );

    try {
      const result = await networkResult(() =>
        rotateJoinCodeAction({
          namespace: namespace.slug,
          space: space.slug,
          idempotencyKey: key,
        }),
      );
      if (!result.ok) {
        clearKeyAfterResult(slot, false, result.code);
        const detail = result.detail ?? unavailableMessage;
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
        receipt:
          "New join code ready. Prompts with the old code will stop working.",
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
            refusalText(t, result) ?? t("web.spaces.spaceExport.unavailable"),
          );
          return;
        }
        dropFreshResume(resume.key);
        stripResumeParam();
      } else if (result.ok || result.messageKey !== connectionMissingKey) {
        dropFreshResume(key);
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
          const saved = saveFreshResume({
            action: "startSpaceExport",
            args: { namespace: namespace.id, space: space.id },
            key: result.key,
            personId: result.personId,
            made: Date.now(),
          });
          if (saved) {
            navigating = true;
            window.location.assign(freshSignInUrl(webBase, result.key));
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
          if (
            own.ok &&
            (own.value.state === "running" || own.value.state === "ready")
          ) {
            setNow(Date.now());
            setExportConflict(undefined);
            setExportError(undefined);
            setExportPollError(false);
            setSpaceExport(own.value);
            setConfirmation(undefined);
            return;
          }
          setExportConflict(
            refusalText(t, result) ??
              t("web.spaces.spaceExport.conflictFallback"),
          );
          setConfirmation(undefined);
          return;
        }
        const detail =
          refusalText(t, result) ?? t("web.spaces.spaceExport.unavailable");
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
    pruneFreshResumes(nowMs);
    const resumeKey = new URLSearchParams(window.location.search).get("resume");
    if (!resumeKey) return;
    const entry = readFreshResume(resumeKey, namespace.id, space.id, nowMs);
    if (!entry || !isOwner) {
      dropFreshResume(resumeKey);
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
      namespace: namespace.slug,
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
        const detail = result.detail ?? unavailableMessage;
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
          t("web.spaces.archive.archivedReceipt", { space: updated.name }),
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
      namespace: namespace.slug,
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
        setRefusal(result.detail ?? unavailableMessage);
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
        t("web.spaces.archive.restoredReceipt", { space: updated.name }),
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
      namespace: namespace.slug,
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
          const detail = result.detail ?? unavailableMessage;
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
        if (confirm) {
          setConfirmation((current) =>
            current?.kind === "delete"
              ? { ...current, error: unavailableMessage }
              : current,
          );
        } else {
          setRefusal(unavailableMessage);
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

  const connectedToolLabel = joinPrompt?.connected_tool
    ? toolLabelFor(joinPrompt.connected_tool)
    : undefined;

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
      label: "Name",
      value: space.name,
      saved: saved === "name",
      edit: {
        label: "Edit Name",
        field: {
          kind: "text",
          label: "Space name",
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
      label: "Address",
      value: (
        <SpaceAddress
          address={formatSpaceAddress(webBase, namespace.slug, space.slug)}
        />
      ),
      hint: "Old links work until another space takes the name.",
      saved: saved === "slug",
      edit: {
        label: "Edit Address",
        field: {
          kind: "text",
          label: "Address",
          initial: space.slug,
          hint: "Old links work until another space takes the name.",
          validate: (value) =>
            value === ""
              ? undefined
              : validateSpaceSlug(
                  value,
                  takenSlugs,
                  {
                    reserved: t("web.spaces.address.reserved", {
                      organization: namespace.name,
                    }),
                    invalid: t("web.spaces.address.invalid"),
                    taken: (suggestion) =>
                      t("web.spaces.address.taken", {
                        organization: namespace.name,
                        suggestion,
                      }),
                  },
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
      label: "About",
      value: space.about ?? (edit === "about" ? "" : "Add a line…"),
      saved: saved === "about",
      edit: {
        label: "Edit About",
        field: {
          kind: "text",
          label: "About",
          initial: space.about ?? "",
          hint: "One line, up to 120 characters.",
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
      label: "Join prompt",
      value: (
        <Disclosure>
          <DisclosureTrigger variant="inline">
            Show join prompt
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
          failedLabel="Copy"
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
      label: "Connected tool",
      value: joinPrompt?.connected_tool ? (
        <>
          <ToolName tool={joinPrompt.connected_tool}>
            {`${toolLabelFor(joinPrompt.connected_tool)} is connected`}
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
        "Choose the tool you use with your agent."
      ),
      saved: saved === "tool",
      edit: {
        label: "Edit connected tool",
        field: {
          kind: "select",
          label: "Tool",
          initial: connectedToolLabel ?? "",
          choices: toolChoices.map(({ code, label }) => ({
            value: label,
            tool: code,
          })),
          hint: "Finish connecting in the tool. Your join prompt stays the same.",
        },
        verb: "Connect tool",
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
            value: space.agentOk ? "Waits for a lead’s OK" : "Joins at once",
            defaultValue: "Joins at once",
            saved: saved === "agent-approval",
            error: edit === "agent-approval" ? editError : undefined,
            pending:
              pending?.kind === "edit" && pending.id === "agent-approval",
            onSave: (value) => {
              void savePatch("edit:agent-approval", "agent-approval", "edit", {
                agent_ok: value === "Waits for a lead’s OK",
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

  const peopleRole = viewRole(space.joiningRole);
  const joiningRow: SpaceSetting = {
    id: "joining-role",
    label: "People who join",
    value: peopleRole,
    defaultValue: "Contributor",
    saved: saved === "joining-role",
    reset: () => {
      void savePatch("reset:joining-role", "joining-role", "reset", {
        joining_role: "contributor",
      });
    },
    edit: {
      label: "Edit joining role",
      field: {
        kind: "select",
        label: "People who join",
        initial: peopleRole,
        choices: joiningRole.options.map((role) => ({ value: viewRole(role) })),
        hint: "Space roles set what people can do here.",
      },
      error: edit === "joining-role" ? editError : undefined,
      pending: pending?.kind === "edit" && pending.id === "joining-role",
      onSave: (value) => {
        const role = joiningRole.safeParse(value.toLowerCase());
        if (role.success)
          void savePatch("edit:joining-role", "joining-role", "edit", {
            joining_role: role.data,
          });
        return undefined;
      },
    },
  };

  const addersValue = addersLabels[space.adders];
  const addersRow: SpaceSetting = {
    id: "adders",
    label: "Who adds people",
    value: addersValue,
    defaultValue: addersLabels.leads,
    saved: saved === "adders",
    reset: () => {
      void savePatch("reset:adders", "adders", "reset", { adders: "leads" });
    },
    edit: {
      label: "Edit who adds people",
      field: {
        kind: "select",
        label: "Who adds people",
        initial: addersValue,
        choices: spaceAdders.options.map((adders) => ({
          value: addersLabels[adders],
        })),
        hint: "Contributors add people as Contributor or Viewer.",
      },
      error: edit === "adders" ? editError : undefined,
      pending: pending?.kind === "edit" && pending.id === "adders",
      onSave: (value) => {
        const adders = spaceAdders.options.find(
          (option) => addersLabels[option] === value,
        );
        if (adders) void savePatch("edit:adders", "adders", "edit", { adders });
        return undefined;
      },
    },
  };

  let viewConfirmation: SpaceSettingsConfirmation | undefined;
  if (confirmation?.kind === "archive" && mayArchive) {
    const { id, counts, error } = confirmation;
    viewConfirmation = {
      kind: "danger",
      dialogKey: id,
      dialog: {
        tone: "danger",
        title: t("web.spaces.archive.confirmTitle", { space: space.name }),
        description: personal
          ? t("web.spaces.archive.descriptionPersonal")
          : t("web.spaces.archive.descriptionOrg"),
        confirmLabel: t("web.spaces.archive.confirmLabel"),
        cancelLabel: t("web.spaces.archive.cancelLabel"),
        confirmLoading: pending?.kind === "archive" || undefined,
        confirmLoadingLabel: t("web.spaces.archive.confirmLoadingLabel"),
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
              {t("web.spaces.archive.agentsDisconnected", {
                count: counts.agents_disconnected,
              })}
            </li>
            <li>
              {t("web.spaces.archive.tasksCanceled", {
                count: counts.tasks_canceled,
              })}
            </li>
            {counts.planned_tasks_returned > 0 && (
              <li>
                {t("web.spaces.archive.plannedTasksReturned", {
                  count: counts.planned_tasks_returned,
                })}
              </li>
            )}
            <li>
              {t("web.spaces.archive.requestsWithdrawn", {
                count: counts.requests_withdrawn,
              })}
            </li>
            <li>
              {t("web.spaces.archive.goalsFrozen", {
                count: counts.goals_frozen,
              })}
            </li>
            {!personal && <li>{t("web.spaces.archive.notified")}</li>}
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
    const instruction = `Type ${name} exactly to confirm.`;
    viewConfirmation = {
      kind: "danger",
      dialogKey: id,
      dialog: {
        variant: "type-to-confirm",
        tone: "danger",
        title: `Delete ${name} for good?`,
        description: "This happens now. There is no trash or restore window.",
        confirmLabel: "Delete for good",
        blockedLabel: "Delete for good",
        cancelLabel: "Keep the space",
        confirmationText: name,
        exactConfirmation: true,
        confirmationLabel: "Space name",
        mismatchMessage: instruction,
        confirmationDescription: instruction,
        confirmLoading: pending?.kind === "delete" || undefined,
        confirmLoadingLabel: "Deleting…",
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
              {t("web.spaces.archive.goalsAndTasks", {
                goals: counts.goals,
                tasks: counts.tasks,
              })}
            </li>
            <li>
              {t("web.spaces.archive.knowledgeEntries", {
                count: counts.knowledge_entries,
              })}
            </li>
            <li>{t("web.spaces.archive.files", { count: counts.files })}</li>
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
      title: t("web.spaces.spaceExport.dialogTitle", { name: space.name }),
      description: t("web.spaces.spaceExport.dialogDescription"),
      children: <p>{t("web.spaces.spaceExport.dialogNote")}</p>,
      label: t("web.spaces.spaceExport.dialogConfirm"),
      cancelLabel: t("web.spaces.spaceExport.dialogCancel"),
      pending: pending?.kind === "export",
      error: confirmation.error,
      onConfirm: () => {
        void startExport();
      },
    };
  } else if (confirmation?.kind === "code" && joinPrompt) {
    viewConfirmation = {
      kind: "action",
      title: "Make a new join code?",
      description: `Prompts for ${space.name} that carry ${joinPrompt.join_code} will stop working. Agents already joined can keep working.`,
      label: "Make a new join code",
      pending: pending?.kind === "code",
      error: confirmation.error,
      onConfirm: () => {
        void confirmRotateJoinCode();
      },
    };
  } else if (confirmation?.kind === "connect" && joinPrompt) {
    const { shown = false, view, prompt } = confirmation;
    viewConfirmation = {
      kind: "action",
      title: `Connect ${confirmation.label}`,
      description: undefined,
      children:
        view.kind === "message" ? (
          <ConnectMessage
            tool={view.id}
            space={space.name}
            message={view.message}
            byHand={view.byHand}
            shown={shown}
            phone={phone}
            offline={false}
          />
        ) : view.kind === "chat" ? (
          <ClaudeConnect
            tool={view}
            prompt={prompt}
            server=""
            connection="ready"
            phone={phone}
            offline={false}
            navigation={navigation}
            onConnectStart={() => undefined}
            onAdmin={() => undefined}
            onCheck={() => undefined}
          />
        ) : (
          <AddressStep
            tool={view}
            phone={phone}
            offline={false}
            navigation={navigation}
            onConnectStart={() => undefined}
          />
        ),
      label: shown ? "Done" : "Check connection",
      cancelLabel: null,
      quiet: true,
      status: confirmation.status,
      pending: pending?.kind === "connect",
      error: confirmation.error,
      onConfirm: () => {
        if (shown) setConfirmation(undefined);
        else void confirmConnect();
      },
    };
  } else if (confirmation?.kind === "visibility") {
    const { value } = confirmation;
    viewConfirmation = {
      kind: "visibility",
      value,
      title: `Make ${space.name} ${value}?`,
      description:
        value === "Open"
          ? `Anyone in ${namespace.name} can find and join this space.`
          : "Only its members and anyone with reach into every space can find it.",
      children: <p>Current members keep their roles.</p>,
      label: `Make ${value}`,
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
    const startAction = (
      <Button
        variant="secondary"
        size="page-action"
        onClick={() => {
          if (!inFlightRef.current) {
            setConfirmation({ kind: "export" });
          }
        }}
      >
        {t("web.spaces.spaceExport.action")}
      </Button>
    );
    const expired =
      spaceExport?.state === "ready" &&
      spaceExport.expires_at !== null &&
      Date.parse(spaceExport.expires_at) <= now;
    if (exportError) {
      exportRow = {
        id: "export",
        label: t("web.spaces.spaceExport.label"),
        value: <bdi>{exportError}</bdi>,
        action: startAction,
      };
    } else if (exportConflict) {
      exportRow = {
        id: "export",
        label: t("web.spaces.spaceExport.label"),
        value: <bdi>{exportConflict}</bdi>,
        hint: t("web.spaces.spaceExport.conflictHint"),
        action: startAction,
      };
    } else if (spaceExport?.state === "running") {
      const progress = spaceExport.progress;
      const counted = progress !== null && progress.total > 0;
      const progressText = counted
        ? t("web.spaces.spaceExport.runningProgress", {
            done: progress.done,
            total: progress.total,
          })
        : t("web.spaces.spaceExport.running");
      exportRow = {
        id: "export",
        label: t("web.spaces.spaceExport.label"),
        value: (
          <SpaceExportProgress
            done={progress?.done}
            total={progress?.total}
            label={progressText}
            meterLabel={t("web.spaces.spaceExport.progressLabel")}
          />
        ),
        hint: exportPollError
          ? t("web.spaces.spaceExport.refreshError")
          : t("web.spaces.spaceExport.runningHint"),
      };
    } else if (spaceExport?.state === "ready" && !expired) {
      const fmt = formats(locale, timeZone);
      const size =
        spaceExport.size !== null ? fmt.size(spaceExport.size) : undefined;
      const expires =
        spaceExport.expires_at !== null
          ? `${fmt.date(spaceExport.expires_at, now)}, ${fmt.time(spaceExport.expires_at)}`
          : undefined;
      const value =
        size && expires
          ? t("web.spaces.spaceExport.readyWithSizeUntil", { size, expires })
          : size
            ? t("web.spaces.spaceExport.readyWithSize", { size })
            : expires
              ? t("web.spaces.spaceExport.readyUntil", { expires })
              : t("web.spaces.spaceExport.ready");
      exportRow = {
        id: "export",
        label: t("web.spaces.spaceExport.label"),
        value,
        hint: t("web.spaces.spaceExport.readyHint"),
        action: (
          <Button
            variant="secondary"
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
            {t("web.spaces.spaceExport.download")}
          </Button>
        ),
      };
    } else if (expired) {
      exportRow = {
        id: "export",
        label: t("web.spaces.spaceExport.label"),
        value: t("web.spaces.spaceExport.expired"),
        hint: t("web.spaces.spaceExport.expiredHint"),
        action: startAction,
      };
    } else if (spaceExport?.state === "failed") {
      exportRow = {
        id: "export",
        label: t("web.spaces.spaceExport.label"),
        value: t("web.spaces.spaceExport.failed"),
        hint: t("web.spaces.spaceExport.failedHint"),
        action: startAction,
      };
    } else if (spaceExport?.state === "voided") {
      exportRow = {
        id: "export",
        label: t("web.spaces.spaceExport.label"),
        value: t("web.spaces.spaceExport.voided"),
        hint: t("web.spaces.spaceExport.voidedHint"),
        action: startAction,
      };
    } else {
      exportRow = {
        id: "export",
        label: t("web.spaces.spaceExport.label"),
        value: t("web.spaces.spaceExport.idle"),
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
                  label: t("web.spaces.archive.rowLabel"),
                  value: t("web.spaces.archive.rowValue"),
                  action: mayArchive ? (
                    <Button
                      ref={archiveButton}
                      loading={pending?.kind === "archive-preview"}
                      onClick={() => {
                        void requestArchive();
                      }}
                    >
                      {t("web.spaces.archive.button")}
                    </Button>
                  ) : undefined,
                },
              ]
            : []),
          {
            id: "delete",
            label: "Delete",
            value: archived
              ? "Permanently deletes the space and everything it holds."
              : "Only an archived space can be deleted.",
            action: mayDelete ? (
              <Button
                ref={deleteButton}
                loading={pending?.kind === "delete-preview"}
                onClick={() => {
                  requestDeletion();
                }}
              >
                Delete…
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
                    Archived
                    {space.archivedBy && (
                      <>
                        {" "}
                        by <bdi>{space.archivedBy}</bdi>
                      </>
                    )}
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
            title="Copy the join prompt"
            backLabel="Back to space settings"
            phone={false}
            onClose={() => {
              setManualCopy(undefined);
            }}
          >
            <ManualCopy
              key={manualAttempt}
              value={manualCopy}
              label="Join prompt to copy by hand"
            />
          </ActionDialog>
        )}
    </>
  );
}
