import { getLocale, getTranslations } from "next-intl/server";
import { host } from "@host";
import { notFound, redirect } from "next/navigation";
import { pageTitleMetadata } from "../page-metadata";

import { readKnowledge } from "../../api/knowledge";
import {
  getNamespacePersonRequest,
  getPersonRequest,
  inboxKnowledgeProposals,
} from "../../api/requests";
import { listSpaceGoals } from "../../api/objects";
import { getTaskRequest, readTask } from "../../api/tasks";
import { emailOffered, isReleased } from "../../capabilities";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { isKnowledgeProposal } from "../../tables/request-notice";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { getViewer } from "../../server/session";
import { basedRouteHref, viewStateKey } from "../../shell/route-navigation";
import { withdrawnBatchDecisions } from "../../views/spaces/requests/knowledge-batch-receipt";
import { DrawnNamespace } from "../layouts/current-namespace";
import { Messages, withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { inboxAddress } from "./notice-namespace";
import {
  hasProposalEntryLink,
  readKnowledgeBatch,
  readKnowledgeEntryLinks,
  withKnowledgeEntryLinks,
} from "./knowledge-batch";
import { withUnlisted } from "./knowledge-unlisted";
import { words, type Search } from "./query-values";
import { guardedRead } from "./read-guard";
import {
  isSupportedFocusedRequest,
  projectFocusedRequest,
  takenBackWords,
} from "./request-projection";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";
import { TaskClient } from "./task-client";
import { canActInSpace, canFileTask } from "./task-projection";
import { readTaskWaitingRequests } from "./task-request";
import { readOfferPeople, readOfferTaker } from "./task-offer-data";
import { TaskOfferConnect } from "./task-offer-client";

export const generateMetadata = pageTitleMetadata("task");

export type TaskParams = { namespace: string; space: string; key: string };

async function readActiveGoals(namespace: string, space: string) {
  const options: { id: string; key: string; title: string }[] = [];
  const seen = new Set<string>();
  const seenIds = new Set<string>();
  let cursor: string | undefined;
  try {
    do {
      if (cursor) {
        if (seen.has(cursor)) break;
        seen.add(cursor);
      }
      const page = await call(listSpaceGoals, {
        namespace,
        space,
        view: "active",
        limit: 100,
        ...(cursor && { cursor }),
      });
      for (const goal of page.items) {
        if (goal.state === "active" && !seenIds.has(goal.id)) {
          seenIds.add(goal.id);
          options.push({ id: goal.id, key: goal.key, title: goal.title });
        }
      }
      cursor = page.next_cursor ?? undefined;
    } while (cursor);
  } catch {
    return [];
  }
  return options;
}

async function readTaskPage(
  { namespace, space, key }: TaskParams,
  focusedParam: string | undefined,
  address: string,
) {
  const [page, task, timeZone, viewer] = await Promise.all([
    readSpacePage({ namespace, space }),
    call(readTask, {
      namespace,
      space,
      task: key,
      include_outline: true,
      limit: getConfig().lists.rows,
    }),
    readFrameTimeZone(),
    getViewer(),
  ]);
  if (task.space.id !== page.space.id) notFound();
  const focusedKey =
    focusedParam && isReleased("focused_view", page.navigation.released)
      ? focusedParam
      : undefined;
  if (
    focusedKey &&
    !getPersonRequest.input.shape.request.safeParse(focusedKey).success
  ) {
    notFound();
  }
  const reader = page.namespace.person_id;
  const canOffer =
    reader &&
    task.offering &&
    canActInSpace({ role: page.space.role, closed: page.closed }) &&
    page.navigation.permissions?.has("write_content");
  const taking =
    canOffer &&
    task.state === "planned" &&
    task.offer?.taken &&
    task.offer.to.id === reader;
  const [
    { waitingRequest, waitingRequests },
    reviewRequest,
    focusedRaw,
    filingGoals,
    offerPeople,
    offerTaker,
  ] = await Promise.all([
    readTaskWaitingRequests(
      {
        namespace: page.namespace.slug,
        space: task.space.slug,
        task,
        reader: page.namespace.person_id,
        focused: focusedKey,
      },
      (input) => call(getTaskRequest, input).catch(() => undefined),
    ),
    task.review_request
      ? call(getTaskRequest, {
          namespace: page.namespace.slug,
          space: task.space.slug,
          request: task.review_request.id,
        }).catch(() => undefined)
      : undefined,
    focusedKey
      ? call(getPersonRequest, {
          namespace: page.namespace.slug,
          space: task.space.slug,
          request: focusedKey,
        }).catch((error: unknown) => {
          if (
            error instanceof WebApiError &&
            error.kind === "problem" &&
            (error.code === "not_found.generic" ||
              error.status === 404 ||
              error.status === 403)
          ) {
            return call(getNamespacePersonRequest, {
              namespace: page.namespace.slug,
              request: focusedKey,
            }).catch(() => null);
          }
          throw error;
        })
      : undefined,
    !page.closed &&
    (page.navigation.permissions?.has("write_content") ?? false) &&
    canFileTask(task, page.namespace.person_id, { role: page.space.role })
      ? readActiveGoals(page.namespace.id, task.space.id)
      : Promise.resolve([]),
    canOffer
      ? readOfferPeople(
          address,
          { namespace: page.namespace.id, space: task.space.id },
          reader,
        )
      : undefined,
    taking ? readOfferTaker(address, page.namespace, task.space) : undefined,
  ]);
  if (focusedKey && !focusedRaw) notFound();
  if (
    focusedRaw &&
    ((focusedRaw.space && focusedRaw.space.id !== task.space.id) ||
      focusedRaw.task?.task_id !== task.task_id)
  ) {
    return {
      kind: "other",
      namespace: page.namespace.id,
      request: focusedRaw.id,
    } as const;
  }
  const knowledgeProposal =
    focusedRaw != null && isKnowledgeProposal(focusedRaw);
  const [t, locale] = await Promise.all([getTranslations(), getLocale()]);
  const proposalErasure =
    focusedRaw && knowledgeProposal && page.space.role === "owner" && viewer
      ? await readTaskProposalErasure(
          page,
          focusedRaw.proposals,
          viewer.userId,
          Object.fromEntries(
            (withdrawnBatchDecisions(t, focusedRaw) ?? []).map(
              ({ id, words }) => [id, words],
            ),
          ),
        )
      : undefined;
  const knowledge =
    focusedRaw && knowledgeProposal && focusedRaw.status === "pending"
      ? await readKnowledgeBatch(
          page.namespace.id,
          page.space,
          focusedRaw,
          page.namespace.person_id,
          { includeHeldEdits: true },
        )
          .then((review) =>
            withUnlisted(
              page.namespace.id,
              page.space,
              focusedRaw,
              page.namespace.person_id,
              review,
            ),
          )
          .then((review) =>
            withKnowledgeEntryLinks(
              page.namespace,
              page.space,
              page.navigation,
              review,
            ),
          )
          .catch((error: unknown) => {
            if (error instanceof WebApiError)
              return {
                detail:
                  error.detail ??
                  t("web.pageServer.task.loadDecisionReviewFailed", {
                    brand: t("brand"),
                  }),
              };
            throw error;
          })
      : undefined;
  if (
    focusedRaw &&
    focusedRaw.kind !== "result" &&
    !knowledgeProposal &&
    !isSupportedFocusedRequest(focusedRaw)
  ) {
    notFound();
  }
  const resolvedBatchHasLink =
    focusedRaw != null &&
    knowledgeProposal &&
    focusedRaw.proposals.length >= 2 &&
    (focusedRaw.status === "resolved" ||
      focusedRaw.status === "approved" ||
      focusedRaw.status === "rejected" ||
      focusedRaw.status === "withdrawn") &&
    hasProposalEntryLink(focusedRaw.words);
  const knowledgeEntries = resolvedBatchHasLink
    ? await readKnowledgeEntryLinks(page.namespace, page.space, page.navigation)
    : undefined;
  const now = Date.now();
  const staleResult =
    focusedRaw?.kind === "result" && focusedRaw.status === "stale"
      ? {
          request: focusedRaw.key ?? focusedRaw.id,
          version:
            focusedRaw.words &&
            "headline" in focusedRaw.words &&
            task.result_version > focusedRaw.words.version
              ? task.result_version
              : undefined,
          replacement:
            reviewRequest?.kind === "result" &&
            reviewRequest.status === "pending" &&
            reviewRequest.id !== focusedRaw.id
              ? {
                  request: reviewRequest.key ?? reviewRequest.id,
                  href: basedRouteHref(host.bases.web, "request", {
                    namespace: page.namespace.slug,
                    space: page.space.slug,
                    key: reviewRequest.key ?? reviewRequest.id,
                  }),
                }
              : undefined,
          history: takenBackWords(t, focusedRaw.taken_back_decisions),
        }
      : undefined;
  const focusedRequest =
    focusedRaw && (isSupportedFocusedRequest(focusedRaw) || knowledgeProposal)
      ? projectFocusedRequest(t, focusedRaw, {
          webBase: host.bases.web,
          locale,
          now,
          timeZone,
          namespace: page.namespace.slug,
          namespaceId: page.namespace.id,
          reader: page.namespace.person_id,
          task: { key: task.key, title: task.title },
          ...(knowledge !== undefined ? { knowledge } : {}),
          ...(knowledgeEntries ? { knowledgeEntries } : {}),
        })
      : undefined;
  const verdictNotMe =
    focusedRaw?.kind === "result" &&
    focusedRaw.space?.id === task.space.id &&
    focusedRaw.resolution?.not_me?.operation === "not_me_request" &&
    focusedRaw.resolution.not_me.state === "available" &&
    focusedRaw.resolution.not_me.mode === "preview"
      ? {
          requestId: focusedRaw.id,
          decisionId: focusedRaw.resolution.not_me.decision,
        }
      : undefined;
  return {
    kind: "open",
    ...page,
    task,
    waitingRequest,
    waitingRequests,
    reviewRequest,
    staleResult,
    focusedRequest,
    proposalErasure,
    verdictNotMe,
    filingGoals,
    offerPeople,
    offerTaker,
    accountId: viewer?.userId,
    clock: { locale, now, timeZone },
  } as const;
}

function TaskPage({
  params,
  searchParams,
}: {
  params: Promise<TaskParams>;
  searchParams?: Promise<Search>;
}) {
  return <TaskRoute params={params} searchParams={searchParams} />;
}

export async function TaskRoute({
  params,
  searchParams,
}: {
  params: Promise<TaskParams>;
  searchParams?: Promise<Search>;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("task");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const [resolvedParams, resolvedSearch] = await Promise.all([
      params,
      searchParams,
    ]);
    return readTaskPage(
      resolvedParams,
      words(resolvedSearch?.request),
      address,
    );
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "other") {
    // Another task's request: the Inbox shows any request by its ID.
    if (!isReleased("inbox", await readReleasedSurfaces()))
      return <LinkNoticePage />;
    redirect(inboxAddress(result.value.namespace, result.value.request).href);
  }
  const {
    namespace,
    space,
    closed,
    navigation,
    task,
    waitingRequest,
    waitingRequests,
    reviewRequest,
    staleResult,
    focusedRequest,
    proposalErasure,
    verdictNotMe,
    filingGoals,
    offerPeople,
    offerTaker,
    accountId,
    clock,
  } = result.value;
  redirectToCurrentSpace(address, "task", await params, space);
  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <TaskClient
        key={viewStateKey(namespace.id, space.id, task.task_id, accountId)}
        namespaceId={namespace.id}
        accountId={accountId}
        scene={{
          namespace: namespace.slug,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        webBase={host.bases.web}
        reader={namespace.person_id}
        space={{ role: space.role, closed }}
        first={{
          ...task,
          files: [],
          result: task.result && {
            ...task.result,
            deliverables: [],
            open: task.result.open.filter(({ passage }) => !passage),
          },
        }}
        waitingRequest={waitingRequest}
        waitingRequests={waitingRequests}
        reviewRequest={reviewRequest}
        staleResult={staleResult}
        focusedRequest={focusedRequest}
        proposalErasure={proposalErasure}
        verdictNotMe={verdictNotMe}
        filingGoals={filingGoals}
        offerPeople={offerPeople}
        offerTaker={offerTaker?.kind}
        offerConnect={
          offerTaker?.kind === "connect" && (
            <Messages areas={["web.connectAi", "ui.spaces"]}>
              <TaskOfferConnect
                data={offerTaker.data}
                webBase={host.bases.web}
                computerAddress={basedRouteHref(host.bases.web, "task", {
                  namespace: namespace.slug,
                  space: space.slug,
                  key: task.key,
                })}
                released={navigation.released}
                restrictedTo={navigation.restrictedTo}
              />
            </Messages>
          )
        }
        clock={clock}
      />
    </>
  );
}

async function readTaskProposalErasure(
  page: Awaited<ReturnType<typeof readSpacePage>>,
  rows: readonly unknown[],
  reader: string,
  labels: Readonly<Record<string, string>>,
) {
  const proposals = inboxKnowledgeProposals
    .safeParse(rows)
    .data?.filter(({ status, erased }) => status !== "pending" && !erased);
  if (!proposals?.length) return;
  const target = { namespace: page.namespace.id, space: page.space.id };
  const targets = await Promise.all(
    proposals.map(async (proposal) => {
      if (proposal.action === "create")
        return [proposal.id, proposal.proposed_title] as const;
      try {
        const entry = await call(readKnowledge, {
          ...target,
          entry: proposal.target.id,
        });
        return entry.name ? ([proposal.id, entry.name] as const) : undefined;
      } catch (error) {
        if (error instanceof WebApiError && error.status !== 401)
          return undefined;
        throw error;
      }
    }),
  );
  return {
    ...target,
    reader,
    labels,
    names: Object.fromEntries(
      targets.flatMap((entry) => (entry ? [entry] : [])),
    ),
    emailOffered: emailOffered((await readDiscovery()).capabilities),
  };
}

export default withAreas(
  [
    "comments",
    "web.fileAttribution",
    "ui.diffView",
    "ui.files",
    "web.knowledge",
    "web.knowledgeErase",
    "ui.knowledgeParts",
    "web.focusedRequest",
    "web.requestReview",
    "requests",
    "web.spaces",
    "tasks",
    "web.taskFiles",
    "web.taskOffer",
  ],
  TaskPage,
);
