"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { useFormats } from "@lorebay/ui/format";
import { Input } from "@lorebay/ui/input";
import type { Translate } from "@lorebay/ui/messages";
import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { useRouter } from "next/navigation";
import {
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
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
import { FrameContext } from "../../shell/frame-context";
import {
  allowedRouteHref,
  basedRouteHref,
  connectToolAddress,
  relayedDecisionsHref,
} from "../../shell/route-navigation";
import { useAppRefresh } from "../../shell/navigation";
import { AgentView } from "../../views/agents/agent-view/agent-view";
import { AgentPromptCopy } from "../../views/agents/join-prompt/join-view";
import { AgentPanelName } from "../layouts/agent-panel";
import { agentDetail, type AgentPageFacts } from "./agents-data";
import { fetchAgentPrompt } from "./agent-prompt-read";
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

function promptTitle(t: Translate, kind: AgentPromptKind): string {
  switch (kind) {
    case "stop":
      return t("web.agentPages.agent.copyStopPrompt");
    case "follow_up":
      return t("web.agentPages.agent.copyFollowUpPrompt");
    case "retry":
      return t("web.agentPages.agent.copyRetryPrompt");
    case "rename":
      return t("web.agentPages.agent.copyRenamePrompt");
  }
}

export default function AgentClient({
  layout,
  namespace,
  permissions,
  viewerId,
  preservedNamespace,
  detail: initialDetail,
  facts,
  managedSpaceIds,
  rejoinSpaceId,
  nowMs,
  backHref: initialBackHref,
  agentViewLines,
  askToDisconnect,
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
  backHref?: string;
  agentViewLines?: ReactNode;
  /** The sign-in an email asks to disconnect. */
  askToDisconnect?: string;
}) {
  const [confirmed, setConfirmed] = useState<{
    source: AgentDetail;
    detail: AgentDetail;
  }>();
  const detail =
    confirmed?.source === initialDetail ? confirmed.detail : initialDetail;
  const onDisconnected = useCallback(
    (result: AgentDetail | string) => {
      setConfirmed((current) => {
        const source =
          current?.source === initialDetail ? current.detail : initialDetail;
        return {
          source: initialDetail,
          detail:
            typeof result === "string"
              ? {
                  ...source,
                  sign_ins: source.sign_ins.map((signIn) =>
                    signIn.id === result
                      ? { ...signIn, state: "disconnected" }
                      : signIn,
                  ),
                }
              : result,
        };
      });
    },
    [initialDetail],
  );
  const t = useTranslations();
  const format = useFormats();
  const router = useRouter();
  const refresh = useAppRefresh();
  const pagePhone = usePhone();
  const panelPhone = useSidePanelPhone();
  const phone = layout === "panel" ? panelPhone : pagePhone;
  const setPanelName = useContext(AgentPanelName);
  useLayoutEffect(() => {
    if (layout !== "panel") return;
    setPanelName(detail.name);
    return () => {
      setPanelName();
    };
  }, [detail.name, layout, setPanelName]);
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
  const [drawn, setDrawn] = useState(initialDetail);
  if (drawn !== initialDetail) {
    setDrawn(initialDetail);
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
    permissions,
    viewerId,
    reloadRoster: refreshRecord,
    onReceipt: showReceipt,
    onDisconnected,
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
      try {
        const response = await fetchAgentPrompt(
          webBase,
          namespace.id,
          detail.id,
          kind,
          params,
        );
        const raw: unknown = await response.json().catch(() => null);
        if (response.ok) {
          const parsed = agentPromptResponse.safeParse(raw);
          if (parsed.success) return { ok: true, prompt: parsed.data.prompt };
          return {
            ok: false,
            message: t("web.agentPages.agent.promptLoadFailed"),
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
              t("web.agentPages.agent.checkInputAndRetry"),
          };
        }
        if (response.status === 404) {
          return {
            ok: false,
            message:
              kind === "retry"
                ? t.rich("web.agentPages.agent.noFailedTask", {
                    name: detail.name,
                    v: (chunks) => <bdi>{chunks}</bdi>,
                  })
                : t("web.agentPages.agent.agentNotFound"),
          };
        }
        if (response.status === 401) {
          router.refresh();
        }
        return {
          ok: false,
          message: t("web.agentPages.agent.promptLoadFailed"),
        };
      } catch {
        setOffline(true);
        refresh();
        return {
          ok: false,
          message: t("web.agentPages.agent.offlineError"),
        };
      }
    },
    [detail.id, detail.name, namespace.id, refresh, router, t, webBase],
  );

  const pasteSheetTitle = detail.vendor.name.trim()
    ? t("web.agentPages.agent.pasteIntoTool", {
        tool: detail.vendor.name.trim(),
      })
    : t("web.agentPages.agent.pasteIntoToolUnknown");

  const openPrompt = useCallback(
    (kind: AgentPromptKind) => {
      if (
        kind === "rename" ||
        (kind === "retry" &&
          !(detail.status === "failed" && detail.status_task))
      ) {
        requestSeq.current += 1;
        setPromptModal({
          kind,
          title: promptTitle(t, kind),
          value: "",
        });
        return;
      }

      const seq = ++requestSeq.current;
      const directTask =
        kind === "retry" && detail.status === "failed" && detail.status_task
          ? { task: detail.status_task.task_id }
          : undefined;
      void (async () => {
        const result = await requestPrompt(kind, directTask);
        if (seq !== requestSeq.current) return;
        if (!result.ok) {
          setPromptModal(
            kind === "retry"
              ? {
                  kind,
                  title: promptTitle(t, kind),
                  value: directTask?.task ?? "",
                  error: result.message,
                }
              : {
                  kind,
                  title: promptTitle(t, kind),
                  error: result.message,
                },
          );
          return;
        }
        setPromptModal(
          kind === "retry"
            ? {
                kind,
                title: pasteSheetTitle,
                value: directTask?.task ?? "",
                prompt: result.prompt,
              }
            : {
                kind,
                title: pasteSheetTitle,
                prompt: result.prompt,
              },
        );
      })();
    },
    [detail.status, detail.status_task, pasteSheetTitle, requestPrompt, t],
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
              ? t("web.agentPages.agent.enterFailedTask")
              : t("web.agentPages.agent.enterNewName"),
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
        setPromptModal((current) =>
          current && current.kind === currentKind
            ? {
                ...current,
                title: pasteSheetTitle,
                loading: false,
                error: undefined,
                prompt: result.prompt,
              }
            : current,
        );
      })();
    },
    [pasteSheetTitle, promptModal, requestPrompt, t],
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
    viewerId,
    namespaceSlug: namespace.slug,
    webBase,
    facts,
    t,
    format,
  });

  const canAct = mapped.isSponsor && detail.disconnected === null;
  const asked = useRef(false);
  useEffect(() => {
    if (!askToDisconnect || !canAct || asked.current) return;
    asked.current = true;
    const signIn = detail.sign_ins.find(({ id }) => id === askToDisconnect);
    if (!signIn || signIn.state === "disconnected" || signIn.ending) return;
    const shared = signIn.agents.filter((each) => !each.ended_at).length > 1;
    if (shared || liveSignInCount > 1) {
      void openSignIn({
        signIn,
        agentId: detail.id,
        agentLiveSignInCount: liveSignInCount,
      });
    } else {
      void openOne({ id: detail.id, name: detail.name, isSponsor: true });
    }
  }, [askToDisconnect, canAct, detail, liveSignInCount, openOne, openSignIn]);
  const agentsHref = allowedRouteHref(
    webBase,
    navigation,
    basedRouteHref(webBase, "my_agents"),
    "my_agents",
  );
  const record = {
    ...mapped.record,
    relayedHref: mapped.isSponsor
      ? relayedDecisionsHref(webBase, navigation, detail.id)
      : undefined,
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
            label: t("web.agentPages.agent.copyFollowUpPrompt"),
            onOpen: () => {
              openPrompt("follow_up");
            },
          },
          {
            label: t("web.agentPages.agent.copyRetryPrompt"),
            onOpen: () => {
              openPrompt("retry");
            },
          },
          {
            label: t("web.agentPages.agent.copyRenamePrompt"),
            onOpen: () => {
              openPrompt("rename");
            },
          },
          {
            label: t("web.agentPages.agent.copyStopPrompt"),
            onOpen: () => {
              openPrompt("stop");
            },
          },
        ]
      : undefined,
    options: canAct
      ? [
          {
            label: t("web.agentPages.agent.disconnectActionPlain", {
              name: `\u2068${detail.name}\u2069`,
            }),
            onOpen: () => {
              void openOne({
                id: detail.id,
                name: detail.name,
                isSponsor: mapped.isSponsor,
              });
            },
          },
        ]
      : undefined,
    onStop: canAct
      ? () => {
          openPrompt("stop");
        }
      : undefined,
    onRetry:
      canAct && detail.status === "failed" && detail.status_task
        ? () => {
            openPrompt("retry");
          }
        : undefined,
    onDisconnect: canAct
      ? () => {
          void openOne({
            id: detail.id,
            name: detail.name,
            isSponsor: mapped.isSponsor,
          });
        }
      : undefined,
    spaces: mapped.record.spaces.map((space) => {
      const leads = mapped.isSponsor || managedSpaceIds.includes(space.id);
      const sourceSpace = detail.spaces.find(({ id }) => id === space.id);
      return detail.disconnected === null &&
        (leads || permissions.includes("manage_agents"))
        ? {
            ...space,
            onRemove: () => {
              void openOne({
                id: detail.id,
                name: detail.name,
                isSponsor: mapped.isSponsor,
                space: {
                  id: space.id,
                  name: space.name,
                  slug: sourceSpace?.slug ?? space.id,
                },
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
              openLabel: t("web.agentPages.agent.disconnectTool"),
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
        title: formModal.prompt ? pasteSheetTitle : formModal.title,
        body: formModal.prompt ? (
          <p style={{ whiteSpace: "pre-line" }}>{formModal.prompt}</p>
        ) : (
          <form id={formId} onSubmit={submitFormPrompt} noValidate>
            <Field invalid={Boolean(formModal.error)}>
              <FieldLabel htmlFor={inputId}>
                {isRetry
                  ? t("web.agentPages.agent.taskKeyOrId")
                  : t("web.agentPages.agent.newName")}
              </FieldLabel>
              <Input
                dir={isRetry ? "ltr" : "auto"}
                id={inputId}
                value={formModal.value}
                placeholder={
                  isRetry
                    ? t("web.agentPages.agent.taskKeyPlaceholder")
                    : detail.name
                }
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
                  {t.rich("web.agentPages.agent.retryDescription", {
                    name: detail.name,
                    v: (chunks) => <bdi>{chunks}</bdi>,
                  })}
                </FieldDescription>
              )}
            </Field>
          </form>
        ),
        actions: formModal.prompt ? (
          <AgentPromptCopy
            size={phone ? "touch" : "page-action"}
            variant="primary"
            text={formModal.prompt}
            label={t("web.agentPages.agent.copyPromptShort")}
          />
        ) : (
          <Button
            size={phone ? "touch" : "page-action"}
            type="submit"
            form={formId}
            variant="primary"
            loading={formModal.loading}
          >
            {isRetry
              ? t("web.agentPages.agent.copyRetryButton")
              : t("web.agentPages.agent.copyRenameButton")}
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
            <p>
              {t.rich("web.agentPages.agent.pastePromptIntoChat", {
                name: detail.name,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
          )}
        </>
      ),
      actions: promptModal.prompt ? (
        <AgentPromptCopy
          size={phone ? "touch" : "page-action"}
          variant="primary"
          text={promptModal.prompt}
          label={t("web.agentPages.agent.copyPromptShort")}
        />
      ) : (
        <Button
          size={phone ? "touch" : "page-action"}
          onClick={() => {
            requestSeq.current += 1;
            setPromptModal(undefined);
          }}
        >
          {t("web.agentPages.agent.close")}
        </Button>
      ),
      onClose: () => {
        requestSeq.current += 1;
        setPromptModal(undefined);
      },
    };
  }, [
    detail.name,
    formId,
    inputId,
    pasteSheetTitle,
    phone,
    promptModal,
    submitFormPrompt,
    t,
  ]);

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
          : t("web.agentPages.agent.readOnlyNote", {
              name: `\u2068${detail.name}\u2069`,
            })
      }
      disconnect={disconnectSelection}
      modal={modal}
      receipt={receipt?.message}
      receiptId={receipt?.id}
      agentViewLines={agentViewLines}
    />
  );
}
