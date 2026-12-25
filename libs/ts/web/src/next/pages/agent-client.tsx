"use client";

import { Button } from "@lorebay/ui/button";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { useRouter } from "next/navigation";
import {
  useCallback,
  useContext,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";
import { z } from "zod";

import {
  agentPromptResponse,
  type AgentDetail,
  type AgentPromptKind,
} from "../../api/agents";
import { routePath } from "../../routes";
import { FrameWebBase } from "../../shell/app-frame";
import { copyText } from "../../shell/copy-text";
import { FrameContext } from "../../shell/frame-context";
import {
  allowedRouteHref,
  basedRouteHref,
  connectToolAddress,
} from "../../shell/route-navigation";
import { useAppRefresh } from "../../shell/navigation";
import { AgentView } from "../../views/agents/agent-view/agent-view";
import { AgentPromptCopy } from "../../views/agents/join-prompt/join-view";
import { agentDetail, type AgentPageFacts } from "./agents-data";
import { useAgentDisconnect } from "./use-agent-disconnect";
import { usePhone } from "./use-phone";

const promptErrorSchema = z.object({
  code: z.string().optional(),
  detail: z.string().optional(),
  fieldErrors: z
    .array(
      z.object({
        field: z.string(),
        code: z.string(),
        detail: z.string().optional(),
      }),
    )
    .optional(),
});

type PromptModalState =
  | {
      kind: "stop" | "follow_up";
      title: string;
      prompt?: string;
      error?: ReactNode;
    }
  | {
      kind: "retry" | "rename";
      title: string;
      value: string;
      prompt?: string;
      error?: ReactNode;
      loading?: boolean;
    };

function promptTitle(kind: AgentPromptKind): string {
  switch (kind) {
    case "stop":
      return "Copy a stop prompt";
    case "follow_up":
      return "Copy a follow-up prompt";
    case "retry":
      return "Copy a retry prompt";
    case "rename":
      return "Copy a rename prompt";
  }
}

function promptCopiedReceipt(kind: AgentPromptKind): string {
  switch (kind) {
    case "stop":
      return "Stop prompt copied.";
    case "follow_up":
      return "Follow-up prompt copied.";
    case "retry":
      return "Retry prompt copied.";
    case "rename":
      return "Rename prompt copied.";
  }
}

export default function AgentClient({
  layout,
  namespace,
  permissions,
  viewerId,
  preservedNamespace,
  detail,
  facts,
  managedSpaceIds,
  rejoinSpaceId,
  nowMs,
  timeZone,
  backHref: initialBackHref,
  agentViewLines,
}: {
  layout: "page" | "panel";
  namespace: { id: string; slug: string; name: string };
  permissions: readonly string[];
  viewerId: string;
  preservedNamespace?: string;
  detail: AgentDetail;
  facts: AgentPageFacts;
  managedSpaceIds: readonly string[];
  rejoinSpaceId?: string;
  nowMs: number;
  timeZone: string | null;
  backHref?: string;
  agentViewLines?: ReactNode;
}) {
  const router = useRouter();
  const refresh = useAppRefresh();
  const pagePhone = usePhone();
  const panelPhone = useSidePanelPhone();
  const phone = layout === "panel" ? panelPhone : pagePhone;
  const frameContext = useContext(FrameContext);
  const webBase = useContext(FrameWebBase);
  const formId = useId();
  const inputId = useId();
  const [receipt, setReceipt] = useState<{ id: number; message: string }>();
  const showReceipt = useCallback((message: string) => {
    setReceipt((previous) => ({ id: (previous?.id ?? 0) + 1, message }));
  }, []);
  const [offline, setOffline] = useState(false);
  // Try again keeps the notice until the server sends the record again.
  const [drawn, setDrawn] = useState(detail);
  if (drawn !== detail) {
    setDrawn(detail);
    setOffline(false);
  }
  const [promptModal, setPromptModal] = useState<PromptModalState>();
  const requestSeq = useRef(0);

  useEffect(() => {
    // Loopback and isolated browser environments can report `navigator.onLine === false`
    // immediately after SSR hydration; track live connectivity transitions instead.
    const onOffline = () => {
      setOffline(true);
    };
    const onOnline = () => {
      setOffline(false);
    };
    window.addEventListener("offline", onOffline);
    window.addEventListener("online", onOnline);
    return () => {
      window.removeEventListener("offline", onOffline);
      window.removeEventListener("online", onOnline);
    };
  }, []);

  // Bulk disconnect reloads after writes that were dropped, too.
  const refreshRecord = useCallback(() => {
    refresh();
    return Promise.resolve();
  }, [refresh]);

  const {
    selection: disconnectSelection,
    openOne,
    openSignIn,
  } = useAgentDisconnect({
    namespaceId: namespace.id,
    namespaceSlug: namespace.slug,
    namespaceName: namespace.name,
    viewerId,
    reloadRoster: refreshRecord,
    onReceipt: showReceipt,
  });

  const liveSignInCount = useMemo(
    () =>
      detail.sign_ins.filter(
        (signIn) => signIn.state !== "disconnected" && signIn.ending == null,
      ).length,
    [detail.sign_ins],
  );

  const requestPrompt = useCallback(
    async (
      kind: AgentPromptKind,
      params?: { task?: string; name?: string },
    ): Promise<
      { ok: true; prompt: string } | { ok: false; message: ReactNode }
    > => {
      const promptPath =
        basedRouteHref(webBase, "home") !== undefined
          ? new URL(
              `${webBase.replace(/\/+$/u, "")}/web/agent-prompt`,
              window.location.origin,
            )
          : new URL("/web/agent-prompt", window.location.origin);
      promptPath.searchParams.set("namespace", namespace.slug);
      promptPath.searchParams.set("agent", detail.id);
      promptPath.searchParams.set("kind", kind);
      if (params?.task !== undefined)
        promptPath.searchParams.set("task", params.task);
      if (params?.name !== undefined)
        promptPath.searchParams.set("name", params.name);

      try {
        const response = await fetch(promptPath.href, {
          cache: "no-store",
          headers: { accept: "application/json" },
        });
        const raw: unknown = await response.json().catch(() => null);
        if (response.ok) {
          const parsed = agentPromptResponse.safeParse(raw);
          if (parsed.success) return { ok: true, prompt: parsed.data.prompt };
          return {
            ok: false,
            message: "Couldn’t load that prompt. Try again.",
          };
        }
        const err = promptErrorSchema.safeParse(raw);
        if (response.status === 422 && err.success) {
          const fieldDetail =
            err.data.fieldErrors?.find(
              (entry) =>
                entry.field === (kind === "retry" ? "task" : "name") ||
                entry.field === "agent",
            )?.detail ?? err.data.fieldErrors?.[0]?.detail;
          return {
            ok: false,
            message:
              fieldDetail ??
              err.data.detail ??
              "Check what you entered and try again.",
          };
        }
        if (response.status === 404) {
          return {
            ok: false,
            message:
              kind === "retry" ? (
                <>
                  <bdi>{detail.name}</bdi> has no failed task with that key or
                  ID.
                </>
              ) : (
                "That agent couldn’t be found."
              ),
          };
        }
        if (response.status === 401) {
          router.refresh();
        }
        return {
          ok: false,
          message: "Couldn’t load that prompt. Try again.",
        };
      } catch {
        setOffline(true);
        refresh();
        return {
          ok: false,
          message: "You appear to be offline. Reconnect and try again.",
        };
      }
    },
    [detail.id, detail.name, namespace.slug, refresh, router, webBase],
  );

  const openPrompt = useCallback(
    (kind: AgentPromptKind) => {
      if (kind === "retry" || kind === "rename") {
        requestSeq.current += 1;
        setPromptModal({
          kind,
          title: promptTitle(kind),
          value: "",
        });
        return;
      }

      const seq = ++requestSeq.current;
      void (async () => {
        const result = await requestPrompt(kind);
        if (seq !== requestSeq.current) return;
        if (!result.ok) {
          setPromptModal({
            kind,
            title: promptTitle(kind),
            error: result.message,
          });
          return;
        }
        try {
          await copyText(result.prompt);
          if (seq !== requestSeq.current) return;
          showReceipt(promptCopiedReceipt(kind));
        } catch {
          if (seq !== requestSeq.current) return;
          setPromptModal({
            kind,
            title: promptTitle(kind),
            prompt: result.prompt,
          });
        }
      })();
    },
    [requestPrompt, showReceipt],
  );

  const submitFormPrompt = useCallback(
    (event: SubmitEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (
        !promptModal ||
        (promptModal.kind !== "retry" && promptModal.kind !== "rename") ||
        promptModal.loading
      ) {
        return;
      }
      const trimmed = promptModal.value.trim();
      if (!trimmed) {
        setPromptModal({
          ...promptModal,
          error:
            promptModal.kind === "retry"
              ? "Enter a failed task key or ID."
              : "Enter a new name.",
        });
        return;
      }

      const seq = ++requestSeq.current;
      const currentKind = promptModal.kind;
      setPromptModal({
        ...promptModal,
        loading: true,
        error: undefined,
        prompt: undefined,
      });

      void (async () => {
        const result = await requestPrompt(
          currentKind,
          currentKind === "retry" ? { task: trimmed } : { name: trimmed },
        );
        if (seq !== requestSeq.current) return;
        if (!result.ok) {
          setPromptModal((current) =>
            current && current.kind === currentKind
              ? { ...current, loading: false, error: result.message }
              : current,
          );
          return;
        }
        try {
          await copyText(result.prompt);
          if (seq !== requestSeq.current) return;
          setPromptModal(undefined);
          showReceipt(promptCopiedReceipt(currentKind));
        } catch {
          if (seq !== requestSeq.current) return;
          setPromptModal((current) =>
            current && current.kind === currentKind
              ? {
                  ...current,
                  loading: false,
                  error: undefined,
                  prompt: result.prompt,
                }
              : current,
          );
        }
      })();
    },
    [promptModal, requestPrompt, showReceipt],
  );

  const released = frameContext?.frame.released ?? new Set<string>();
  const navigation = {
    released,
    restrictedTo: frameContext?.frame.restrictedTo,
    namespace: namespace.slug,
    permissions: new Set(permissions),
    spaces: frameContext?.frame.spaces,
    onNavigate:
      frameContext?.navigate ??
      ((href: string) => {
        router.push(href);
      }),
  };

  const mapped = agentDetail(detail, {
    nowMs,
    timeZone,
    viewerId,
    namespaceSlug: namespace.slug,
    webBase,
    facts,
  });

  const canAct = mapped.isSponsor && detail.disconnected === null;
  const agentsHref = allowedRouteHref(
    webBase,
    navigation,
    basedRouteHref(webBase, "my_agents"),
    "my_agents",
  );
  const record = {
    ...mapped.record,
    onReturn:
      mapped.isSponsor &&
      detail.disconnected !== null &&
      rejoinSpaceId &&
      agentsHref
        ? () => {
            window.location.assign(
              connectToolAddress(agentsHref, namespace.slug, rejoinSpaceId),
            );
          }
        : undefined,
    prompts: canAct
      ? [
          {
            label: "Copy a follow-up prompt",
            onOpen: () => {
              openPrompt("follow_up");
            },
          },
          {
            label: "Copy a retry prompt",
            onOpen: () => {
              openPrompt("retry");
            },
          },
          {
            label: "Copy a rename prompt",
            onOpen: () => {
              openPrompt("rename");
            },
          },
          {
            label: "Copy a stop prompt",
            onOpen: () => {
              openPrompt("stop");
            },
          },
        ]
      : undefined,
    options: canAct
      ? [
          {
            label: `Disconnect ${detail.name}…`,
            onOpen: () => {
              void openOne({ id: detail.id, name: detail.name });
            },
          },
        ]
      : undefined,
    onStop: canAct
      ? () => {
          openPrompt("stop");
        }
      : undefined,
    onDisconnect: canAct
      ? () => {
          void openOne({ id: detail.id, name: detail.name });
        }
      : undefined,
    spaces: mapped.record.spaces.map((space) => {
      const leads = mapped.isSponsor || managedSpaceIds.includes(space.id);
      return detail.disconnected === null &&
        (leads || permissions.includes("manage_agents"))
        ? {
            ...space,
            onRemove: () => {
              void openOne({
                id: detail.id,
                name: detail.name,
                space,
                // Anyone else who may remove the agent has to name its sponsor.
                sponsor: leads ? undefined : detail.sponsor,
              });
            },
          }
        : space;
    }),
    signIns: mapped.record.signIns.map((entry) => {
      const source = detail.sign_ins.find((signIn) => signIn.id === entry.id);
      if (!source || !canAct) return entry;
      const triggerDisconnect = () => {
        void openSignIn({
          signIn: source,
          agentId: detail.id,
          agentLiveSignInCount: liveSignInCount,
        });
      };
      return {
        ...entry,
        ...(entry.shared
          ? {
              shared: {
                ...entry.shared,
                onDisconnect: triggerDisconnect,
              },
            }
          : {}),
        ...(mapped.record.signIns.length >= 2
          ? {
              onOpen: triggerDisconnect,
              openLabel: "Disconnect this tool…",
            }
          : {}),
      };
    }),
  };

  const baseAgentsHref =
    initialBackHref ??
    basedRouteHref(webBase, "my_agents") ??
    routePath("my_agents");
  const backUrl = new URL(baseAgentsHref, "https://lorebay.example.com");
  if (preservedNamespace) {
    backUrl.searchParams.set("namespace", namespace.slug);
  }
  const backHref = baseAgentsHref.startsWith("http")
    ? backUrl.href
    : `${backUrl.pathname}${backUrl.search}`;

  const modal = useMemo(() => {
    if (!promptModal) return undefined;
    if (promptModal.kind === "retry" || promptModal.kind === "rename") {
      const formModal = promptModal;
      const isRetry = formModal.kind === "retry";
      return {
        title: formModal.title,
        body: (
          <form id={formId} onSubmit={submitFormPrompt} noValidate>
            <Field invalid={Boolean(formModal.error)}>
              <FieldLabel htmlFor={inputId}>
                {isRetry ? "Task key or ID" : "New name"}
              </FieldLabel>
              <Input
                id={inputId}
                value={formModal.value}
                placeholder={isRetry ? "T-4" : detail.name}
                aria-required="true"
                onValueChange={(value) => {
                  requestSeq.current += 1;
                  setPromptModal((current) =>
                    current &&
                    (current.kind === "retry" || current.kind === "rename") &&
                    current.kind === formModal.kind
                      ? {
                          ...current,
                          value,
                          loading: false,
                          error: undefined,
                          prompt: undefined,
                        }
                      : current,
                  );
                }}
              />
              {formModal.error && <FieldError>{formModal.error}</FieldError>}
              {isRetry && (
                <FieldDescription>
                  Paste the key (like T-4) or ID of a failed task {detail.name}{" "}
                  worked on.
                </FieldDescription>
              )}
            </Field>
            {formModal.prompt && (
              <>
                <p style={{ whiteSpace: "pre-line" }}>{formModal.prompt}</p>
                <p>Paste this prompt into {detail.name}’s chat.</p>
              </>
            )}
          </form>
        ),
        actions: formModal.prompt ? (
          <AgentPromptCopy
            size={phone ? "touch" : "page-action"}
            variant="primary"
            text={formModal.prompt}
            label={formModal.title}
          />
        ) : (
          <Button
            size={phone ? "touch" : "page-action"}
            type="submit"
            form={formId}
            variant="primary"
            loading={formModal.loading}
          >
            {isRetry ? "Copy retry prompt" : "Copy rename prompt"}
          </Button>
        ),
        onClose: () => {
          requestSeq.current += 1;
          setPromptModal(undefined);
        },
      };
    }

    return {
      title: promptModal.title,
      body: promptModal.error ? (
        <p role="alert">{promptModal.error}</p>
      ) : (
        <>
          <p style={{ whiteSpace: "pre-line" }}>{promptModal.prompt}</p>
          {promptModal.kind !== "stop" && (
            <p>Paste this prompt into {detail.name}’s chat.</p>
          )}
        </>
      ),
      actions: promptModal.prompt ? (
        <AgentPromptCopy
          size={phone ? "touch" : "page-action"}
          variant="primary"
          text={promptModal.prompt}
          label={promptModal.title}
        />
      ) : (
        <Button
          size={phone ? "touch" : "page-action"}
          onClick={() => {
            requestSeq.current += 1;
            setPromptModal(undefined);
          }}
        >
          Close
        </Button>
      ),
      onClose: () => {
        requestSeq.current += 1;
        setPromptModal(undefined);
      },
    };
  }, [detail.name, formId, inputId, phone, promptModal, submitFormPrompt]);

  return (
    <AgentView
      phone={phone}
      layout={layout}
      state="ready"
      released={released}
      record={record}
      navigation={navigation}
      backHref={backHref}
      offline={offline ? refresh : undefined}
      readOnlyNote={
        mapped.isSponsor
          ? undefined
          : `You’re viewing ${detail.name}. Only its sponsor can copy prompts or disconnect it.`
      }
      disconnect={disconnectSelection}
      modal={modal}
      receipt={receipt?.message}
      receiptId={receipt?.id}
      agentViewLines={agentViewLines}
    />
  );
}
