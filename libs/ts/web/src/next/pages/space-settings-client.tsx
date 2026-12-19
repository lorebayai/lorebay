"use client";

import { CodeBlock } from "@lorebay/ui/code-block";
import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { useRouter } from "next/navigation";
import {
  Fragment,
  useEffect,
  useRef,
  useState,
  useTransition,
  type ReactNode,
} from "react";

import {
  joinPromptAnswer,
  type JoinPromptAnswer,
  type JoinPromptTool,
} from "../../api/space-settings";
import { routePath } from "../../routes";
import { newIdempotencyKey } from "../../shell/action-result";
import css from "./space-settings-client.module.css";
import { ActionDialog } from "../../shell/dialog-parts";
import type { RouteNavigation } from "../../shell/route-navigation";
import { settingsCompactViewport } from "../../shell/settings-frame";
import {
  SpaceAddress,
  SpaceSettingsView,
  type SpaceAdvancedSettings,
  type SpaceSetting,
  type SpaceSettingsConfirmation,
} from "../../views/spaces/spaces/space-settings/space-settings-view";
import {
  changeSpaceAction,
  rotateJoinCodeAction,
} from "../actions/space-settings";
import { networkResult } from "./network-result";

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
  readonly about: string | null;
  readonly agentOk: boolean;
  readonly agentRole: "contributor" | "viewer";
}

export interface SpaceSettingsClientProps {
  readonly namespace: SpaceSettingsNamespace;
  readonly space: SpaceSettingsSpace;
  readonly joinPrompt: JoinPromptAnswer;
  readonly navigation: RouteNavigation;
  readonly webBase: string;
  readonly personal: boolean;
  readonly spaceBanner?: ReactNode;
  readonly spaceAdvancedSettings?: ReactNode;
}

const toolChoices: readonly { code: JoinPromptTool; label: string }[] = [
  { code: "claude-code", label: "Claude Code" },
  { code: "claude-app", label: "Claude app" },
  { code: "chatgpt", label: "ChatGPT" },
  { code: "codex", label: "Codex" },
  { code: "cursor", label: "Cursor" },
  { code: "copilot-cli", label: "Copilot CLI" },
  { code: "gemini-cli", label: "Gemini CLI" },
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
  | { readonly kind: "connect" };

type ConfirmationState =
  | { readonly kind: "code"; readonly error?: string }
  | {
      readonly kind: "connect";
      readonly tool: JoinPromptTool;
      readonly label: string;
      readonly step: string;
      readonly error?: string;
    };

type StepBlock =
  | { readonly kind: "text"; readonly text: string }
  | { readonly kind: "code"; readonly lang: string; readonly text: string };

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

function joinPromptEndpoint(
  webBase: string,
  namespaceSlug: string,
  spaceSlug: string,
  tool: JoinPromptTool,
): string {
  const url = new URL(webBase.replace(/\/+$/u, "") + "/web/join-prompt");
  url.searchParams.set("namespace", namespaceSlug);
  url.searchParams.set("space", spaceSlug);
  url.searchParams.set("tool", tool);
  return url.toString();
}

function parseConnectStep(step: string): readonly StepBlock[] {
  const blocks: StepBlock[] = [];
  const textLines: string[] = [];
  const codeLines: string[] = [];
  let inFence = false;
  let fenceLang = "";

  const flushText = () => {
    const raw = textLines.join("\n").trim();
    textLines.length = 0;
    if (!raw) return;
    for (const paragraph of raw.split(/\n[ \t]*\n/u)) {
      const cleaned = paragraph.trim();
      if (cleaned) blocks.push({ kind: "text", text: cleaned });
    }
  };

  for (const line of step.split(/\r?\n/u)) {
    const trimmed = line.trimStart();
    if (!inFence && trimmed.startsWith("```")) {
      flushText();
      fenceLang = trimmed.slice(3).trim().toLowerCase();
      inFence = true;
      continue;
    }
    if (inFence && line.trim() === "```") {
      blocks.push({
        kind: "code",
        lang: fenceLang,
        text: codeLines.join("\n"),
      });
      codeLines.length = 0;
      fenceLang = "";
      inFence = false;
      continue;
    }
    (inFence ? codeLines : textLines).push(line);
  }

  if (inFence) {
    blocks.push({ kind: "code", lang: fenceLang, text: codeLines.join("\n") });
  } else {
    flushText();
  }
  return blocks;
}

function blockLabel(lang: string): string {
  switch (lang) {
    case "toml":
      return "TOML";
    case "yaml":
    case "yml":
      return "YAML";
    case "bash":
    case "sh":
    case "shell":
      return "Commands";
    default:
      return lang ? lang.toUpperCase() : "Snippet";
  }
}

function TextLines({ text }: { text: string }) {
  const lines = text.split("\n");
  return (
    <>
      {lines.map((line, index) => (
        <Fragment key={index}>
          {index > 0 && <br />}
          {line}
        </Fragment>
      ))}
    </>
  );
}

function ConnectSteps({ step }: { step: string }) {
  return (
    <div className={css.steps}>
      {parseConnectStep(step).map((block, index) => {
        if (block.kind === "text") {
          return (
            <p key={index}>
              <TextLines text={block.text} />
            </p>
          );
        }
        if (
          (block.lang === "bash" ||
            block.lang === "sh" ||
            block.lang === "shell") &&
          !block.text.includes("\n")
        ) {
          return <CodeBlock key={index} variant="command" text={block.text} />;
        }
        if (block.lang === "json") {
          return (
            <CodeBlock
              key={index}
              variant="json"
              label="JSON"
              text={block.text}
            />
          );
        }
        return (
          <CodeBlock
            key={index}
            variant="prompt"
            label={blockLabel(block.lang)}
            text={block.text}
          />
        );
      })}
    </div>
  );
}

async function fetchJoinPrompt(
  webBase: string,
  namespaceSlug: string,
  spaceSlug: string,
  tool: JoinPromptTool,
): Promise<
  | { readonly ok: true; readonly answer: JoinPromptAnswer }
  | { readonly ok: false; readonly reload?: boolean; readonly detail: string }
> {
  try {
    const response = await fetch(
      joinPromptEndpoint(webBase, namespaceSlug, spaceSlug, tool),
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
    if (!parsed.success) {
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
  navigation,
  webBase,
  personal,
  spaceBanner,
  spaceAdvancedSettings,
}: SpaceSettingsClientProps) {
  const router = useRouter();
  const [, startTransition] = useTransition();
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

  const currentPrompt = joinPrompt.prompt;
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

  const inFlightRef = useRef(false);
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
    startTransition(() => {
      if (next.slug && next.slug !== prevSlug) {
        router.replace(settingsAddress(webBase, namespace.slug, next.slug));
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
    patch: {
      name?: string;
      about?: string | null;
      slug?: string;
      agent_ok?: boolean;
      agent_role?: "contributor" | "viewer";
    },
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
      const result = await networkResult(
        () =>
          changeSpaceAction({
            namespace: namespace.slug,
            space: space.slug,
            ...patch,
            idempotencyKey: key,
          }),
        unavailableMessage,
      );
      if (!result.ok) {
        clearKeyAfterResult(slot, false, result.code);
        const detail = result.detail ?? unavailableMessage;
        if (mode === "edit") {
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
        about: updated.about ?? null,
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
      finishWrite({ id: rowId, slug: updated.slug });
    } finally {
      inFlightRef.current = false;
      setPending(null);
    }
  }

  async function submitToolChoice(label: string) {
    if (inFlightRef.current) return;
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
        space.slug,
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
      setJoinPrompt((current) => ({
        ...next,
        connected_tool: next.connected_tool ?? current.connected_tool,
      }));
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
          step: next.connect_step,
        });
      }
    } finally {
      inFlightRef.current = false;
      setPending(null);
    }
  }

  async function confirmConnect() {
    if (inFlightRef.current || confirmation?.kind !== "connect") return;
    inFlightRef.current = true;
    setPending({ kind: "connect" });
    setConfirmation((current) =>
      current?.kind === "connect" ? { ...current, error: undefined } : current,
    );

    try {
      const result = await fetchJoinPrompt(
        webBase,
        namespace.slug,
        space.slug,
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
      setJoinPrompt((current) => ({
        ...next,
        connected_tool: next.connected_tool ?? current.connected_tool,
      }));
      setManualCopy(undefined);
      const label = confirmation.label;
      setConfirmation(undefined);
      if (next.connected_tool) {
        const connectedLabel = toolLabelFor(next.connected_tool);
        setReceipt(`${connectedLabel} is connected.`);
        setRefusal(undefined);
        setSaved(undefined);
      } else {
        setRefusal(
          `${label} hasn’t connected yet. Finish signing in from ${label}, then check again.`,
        );
      }
    } finally {
      inFlightRef.current = false;
      setPending(null);
    }
  }

  async function confirmRotateJoinCode() {
    if (inFlightRef.current || confirmation?.kind !== "code") return;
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
      const result = await networkResult(
        () =>
          rotateJoinCodeAction({
            namespace: namespace.slug,
            space: space.slug,
            idempotencyKey: key,
          }),
        unavailableMessage,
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
      setJoinPrompt((current) => ({
        ...result.value,
        connected_tool: result.value.connected_tool ?? current.connected_tool,
      }));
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

  const connectedToolLabel = joinPrompt.connected_tool
    ? toolLabelFor(joinPrompt.connected_tool)
    : undefined;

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
          void savePatch("edit:name", "name", "edit", { name: value });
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
              <TextLines text={joinPrompt.prompt} />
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
      value: connectedToolLabel
        ? `${connectedToolLabel} is connected`
        : "Choose the tool you use with your agent.",
      saved: saved === "tool",
      edit: {
        label: "Edit connected tool",
        field: {
          kind: "select",
          label: "Tool",
          initial: connectedToolLabel ?? "",
          choices: toolChoices.map(({ label }) => ({ value: label })),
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
    joinCode: {
      value: joinPrompt.join_code,
      onReissue: () => {
        if (!inFlightRef.current) {
          setManualCopy(undefined);
          setConfirmation({ kind: "code" });
        }
      },
    },
  };

  let viewConfirmation: SpaceSettingsConfirmation | undefined;
  if (confirmation?.kind === "code") {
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
  } else if (confirmation?.kind === "connect") {
    viewConfirmation = {
      kind: "action",
      title: `Connect ${confirmation.label}`,
      description:
        "Finish connecting in your tool, then paste this space’s join prompt into its chat.",
      children: <ConnectSteps step={confirmation.step} />,
      label: "I connected the tool",
      cancelLabel: "Cancel",
      pending: pending?.kind === "connect",
      error: confirmation.error,
      onConfirm: () => {
        void confirmConnect();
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
        pending={pending !== null}
        general={generalRows}
        agents={agentRows}
        danger={[]}
        advanced={advanced}
        advancedOpen={advancedOpen}
        onAdvanced={setAdvancedOpen}
        edit={edit}
        onEdit={beginEdit}
        confirmation={viewConfirmation}
        onCloseConfirmation={() => {
          if (inFlightRef.current) return;
          idempotencyKeysRef.current.delete("rotate-join-code");
          setConfirmation(undefined);
        }}
        receipt={receipt}
        refusal={refusal}
        spaceBanner={spaceBanner}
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
