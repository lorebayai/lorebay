import { agentName } from "../agent-name";
import "server-only";

import {
  legacyProposalId,
  proposalDecisionSource,
} from "../api/proposal-decision";

import { host } from "@host";
import { cache } from "react";
import { getLocale, getTranslations } from "next-intl/server";

import type { Translate } from "@lorebay/ui/messages";
import { formats } from "@lorebay/ui/format";
import {
  goalEditSourceFromTerms,
  type GoalEditMember,
  type GoalEditSource,
  type GoalEdits,
} from "../api/decision-review";
import { getLink } from "../api/keys";
import { listMembers } from "../api/space-members";
import { targetWrites } from "../api/inbox-decisions";
import { goalConfirmationPreview } from "../api/goal-confirmation";
import { newIdempotencyKey } from "../shell/action-result";
import { WebApiError } from "./caller";
import { withPageQuery } from "../routes/web-address";
import { getNamespace } from "../api/namespaces";
import { getGoal } from "../api/objects";
import {
  getNamespacePersonRequest,
  getPersonRequest,
  type PersonRequestDetail,
  type RequestKnowledgeProposal,
} from "../api/requests";
import {
  readKnowledgeBatch,
  withKnowledgeEntryLinks,
} from "../next/pages/knowledge-batch";
import { inboxAddress } from "../next/pages/notice-namespace";
import { isReleased } from "../capabilities";
import { routePath } from "../routes";
import type { RouteNavigation } from "../shell/route-navigation";
import { initials } from "../views/people/members/model";
import type {
  ApprovalStepUpModel,
  GoalDecisionStepUpModel,
  GoalStepUpModel,
  RequestStepUpModel,
  RuleStepUpAsker,
  RuleStepUpChange,
  RuleStepUpHears,
} from "../views/spaces/requests/step-up/rule-step-up-model";
import { webAddress } from "./address";
import { call } from "./caller";
import { readDiscovery, readReleasedSurfaces } from "./discovery";
import { readFrameTimeZone } from "./frame";
import { frameAvailability, spaceModeEntries } from "./frame-counts";
import { namesOf } from "./knowledge-review";
import { pageNamespace, type PageNamespace } from "./namespace";
import { readSpace } from "./space";

export type {
  ApprovalStepUpModel,
  GoalDecisionStepUpModel,
  GoalStepUpModel,
  RequestStepUpModel,
} from "../views/spaces/requests/step-up/rule-step-up-model";

async function readEligibleMembers(
  namespace: string,
  space: string,
): Promise<GoalEditMember[]> {
  const members: GoalEditMember[] = [];
  let cursor: string | undefined;
  try {
    do {
      const page = await call(listMembers, {
        namespace,
        space,
        kind: "person",
        limit: 100,
        ...(cursor ? { cursor } : {}),
      });
      for (const item of page.items) {
        if (item.former) continue;
        if (item.role === "viewer" || item.space_role_cap?.role === "viewer") {
          continue;
        }
        members.push({ id: item.person.id, name: item.person.name });
      }
      cursor = page.next_cursor ?? undefined;
    } while (cursor);
  } catch (error) {
    if (error instanceof WebApiError && error.status === 403) {
      return [];
    }
    throw error;
  }
  return members;
}

const hasOp = (ops: readonly { operation: string }[], name: string) =>
  ops.some((decision) => decision.operation === name);

function askerOf(
  t: Translate,
  request: PersonRequestDetail,
  reader?: string,
): RuleStepUpAsker {
  const asker = request.asker;
  if (asker?.kind === "agent") {
    return {
      kind: "agent",
      name: agentName(t, asker.name, asker.sponsor, reader),
      bareName: asker.name,
      sponsorName: asker.sponsor.name,
      harness: asker.vendor?.name,
    };
  }
  if (request.requester_agent_name && request.requester_agent_id) {
    return {
      kind: "agent",
      name: request.requester_agent_name,
      sponsorName: request.requested_by,
    };
  }
  const name =
    asker?.kind === "person"
      ? (asker.name ?? request.requested_by)
      : request.requested_by;
  return {
    kind: "person",
    name,
    initials: initials(name),
  };
}

function hearsOf(
  request: PersonRequestDetail,
  asker: RuleStepUpAsker,
  changes: readonly RuleStepUpChange[],
  viewerPersonId: string | undefined,
): RuleStepUpHears {
  if (request.status === "withdrawn") return null;
  const open = changes.filter(
    (change) => change.kind === "open" || change.kind === "unlisted_open",
  );
  if (open.length === 0) return null;
  const openDetailed = open.filter((change) => change.kind === "open");
  if (
    openDetailed.length === open.length &&
    openDetailed.every((change) => change.isReversal)
  ) {
    return null;
  }
  if (request.asker?.kind === "agent") {
    if (request.asker.sponsor.id !== viewerPersonId) {
      return {
        kind: "both",
        agent: request.asker.name,
        person: request.asker.sponsor.name,
      };
    }
    return { kind: "one", name: request.asker.name };
  }
  if (asker.kind === "agent") {
    return { kind: "one", name: asker.name };
  }
  if (request.asker?.id && request.asker.id === viewerPersonId) return null;
  return { kind: "one", name: asker.name };
}

export type ResolvedRuleStepUpLink = {
  namespaceId: string;
  namespaceSlug: string;
  spaceId?: string;
  requestId: string;
};

export async function resolveRuleStepUpLink(
  token: string,
): Promise<ResolvedRuleStepUpLink | undefined> {
  const [namespace, released] = await Promise.all([
    pageNamespace(),
    readReleasedSurfaces(),
  ]);
  const canJoin =
    isReleased("namespace_page", released) ||
    isReleased("space_pages", released);
  const link = await call(getLink, {
    namespace: namespace.id,
    token,
    expect: "r",
    offer_join: canJoin ? true : undefined,
  });
  if (link.kind !== "request") return undefined;
  return {
    namespaceId: link.namespace.id,
    namespaceSlug: link.namespace.slug,
    ...(link.space ? { spaceId: link.space.id } : {}),
    requestId: link.id,
  };
}

function requestAsTitle(proposal: RequestKnowledgeProposal): string {
  const { newName, proposedPath } = namesOf(proposal);
  return newName || proposedPath || proposal.target.title;
}

const readRuleStepUpOnce = cache((token: string, allowClosed: boolean) =>
  readRuleStepUpImpl(token, { allowClosed }),
);

export async function readRuleStepUp(
  token: string,
  options: { allowClosed?: boolean; shown?: readonly string[] } = {},
): Promise<
  RequestStepUpModel | { kind: "redirect"; href: string } | undefined
> {
  if (!options.shown?.length)
    return readRuleStepUpOnce(token, Boolean(options.allowClosed));
  return readRuleStepUpImpl(token, options);
}

async function readRuleStepUpImpl(
  token: string,
  options: { allowClosed?: boolean; shown?: readonly string[] } = {},
): Promise<
  RequestStepUpModel | { kind: "redirect"; href: string } | undefined
> {
  const [namespace, resolved, released, locale, timeZone] = await Promise.all([
    pageNamespace(),
    resolveRuleStepUpLink(token),
    readReleasedSurfaces(),
    getLocale(),
    readFrameTimeZone(),
  ]);
  if (!resolved) return undefined;

  const request = resolved.spaceId
    ? await call(getPersonRequest, {
        namespace: resolved.namespaceId,
        space: resolved.spaceId,
        request: resolved.requestId,
      })
    : await call(getNamespacePersonRequest, {
        namespace: resolved.namespaceId,
        request: resolved.requestId,
      });
  const hasReusableProof =
    request.step_up?.decisions.some(
      (decision) => decision.requires_step_up && !decision.fresh_sign_in,
    ) ?? false;

  const isGoalDecision =
    request.kind === "proposal" && request.target?.kind === "goal";
  const isApproval = request.kind === "approval";
  if (
    !options.allowClosed &&
    !request.step_up &&
    request.kind !== "achievement" &&
    !isGoalDecision &&
    !isApproval
  )
    return undefined;

  const shown = new Set(options.shown);
  const ruleProposals = request.proposals.filter((item) => item.rule_change);
  if (
    !options.allowClosed &&
    ruleProposals.length === 0 &&
    request.kind !== "achievement" &&
    !isGoalDecision &&
    !isApproval
  )
    return undefined;

  const hasPendingRules = ruleProposals.some(
    (item) => item.status === "pending",
  );
  const displayedProposals = request.proposals.filter(
    (item) => item.rule_change || shown.has(item.id),
  );
  const record: PageNamespace =
    resolved.namespaceId === namespace.id
      ? namespace
      : await call(getNamespace, { namespace: resolved.namespaceId }).then(
          (found) => ({
            ...found,
            permissions: new Set(found.permissions),
          }),
        );
  const viewerPersonId = record.person_id;
  const [space, discovery] = await Promise.all([
    resolved.spaceId
      ? readSpace(resolved.namespaceId, resolved.spaceId)
      : Promise.resolve(undefined),
    host.restrictedTo ? readDiscovery() : undefined,
  ]);
  const restrictedTo = discovery
    ? space
      ? (spaceModeEntries(
          discovery,
          { namespace: record, space, released, locale },
          frameAvailability(discovery, record, locale).restrictedTo,
        ) ?? null)
      : (frameAvailability(discovery, record, locale).restrictedTo ?? null)
    : null;
  const spaces = space
    ? [
        {
          id: space.id,
          href: routePath("space", {
            namespace: resolved.namespaceSlug,
            space: space.slug,
          }),
          lead: space.role === "owner" || space.role === "admin",
        },
      ]
    : [];
  if (isApproval) {
    const words =
      request.words && "action" in request.words ? request.words : undefined;
    const closed = request.status !== "pending";
    const stepUpApprove = request.step_up?.decisions.find(
      (decision) =>
        decision.operation === "approve_request" && decision.requires_step_up,
    );
    if (closed) {
      if (!options.allowClosed || (!words?.gate && !words?.server_acted)) {
        return undefined;
      }
    } else if (!stepUpApprove) {
      return undefined;
    }
    const declineDecision =
      request.step_up?.decisions.find(
        (decision) => decision.operation === "decline_request",
      ) ??
      request.decisions.find(
        (decision) => decision.operation === "decline_request",
      );
    const approveVersion =
      typeof stepUpApprove?.bound.version === "number"
        ? stepUpApprove.bound.version
        : undefined;
    const approvePreview =
      typeof stepUpApprove?.bound.preview === "string"
        ? stepUpApprove.bound.preview
        : undefined;
    const declineVersion =
      typeof declineDecision?.bound.version === "number"
        ? declineDecision.bound.version
        : approveVersion;
    const canApprove =
      !closed && Boolean(stepUpApprove) && approveVersion !== undefined;
    const canDecline =
      !closed && Boolean(declineDecision) && declineVersion !== undefined;
    const readOnly = !closed && !canApprove && !canDecline;
    const t = await getTranslations();
    const asker = askerOf(t, request, viewerPersonId);
    const fmt = formats(locale, timeZone);
    const targetKind = request.target?.kind;
    const targetKey = request.target?.key ?? undefined;
    const targetHref =
      space &&
      targetKey &&
      targetKind === "task" &&
      isReleased("space_pages", released)
        ? webAddress(
            host.bases,
            routePath("task", {
              namespace: resolved.namespaceSlug,
              space: space.slug,
              key: targetKey,
            }),
          ).href
        : space &&
            targetKey &&
            targetKind === "goal" &&
            isReleased("goal_page", released)
          ? webAddress(
              host.bases,
              routePath("goal", {
                namespace: resolved.namespaceSlug,
                space: space.slug,
                key: targetKey,
              }),
            ).href
          : undefined;
    const targetTitle = request.target?.title ?? space?.name ?? record.name;
    const preview =
      words && "preview" in words
        ? words.preview?.filter(
            (item): item is string => typeof item === "string",
          )
        : undefined;
    return {
      kind: "approval",
      hasReusableProof,
      changes: [],
      action: words?.action ?? "",
      gate: words?.gate ?? "",
      ...(words?.gate_wording ? { gateWording: words.gate_wording } : {}),
      values: words?.values ?? [],
      ...(preview?.length ? { preview } : {}),
      meanwhile: words?.meanwhile ?? null,
      ...(words?.server_acted ? { serverActed: true } : {}),
      ...(isReleased("recovery", released)
        ? {
            recoveryHref: webAddress(host.bases, routePath("forgot_password"))
              .href,
          }
        : {}),
      frequencyNote: t("web.stepUp.askedOnceAnHour"),
      resolvedByViewer: Boolean(
        viewerPersonId && request.resolution?.by?.id === viewerPersonId,
      ),
      canApprove,
      canDecline,
      readOnly,
      approveVersion,
      ...(approvePreview !== undefined ? { approvePreview } : {}),
      declineVersion,
      token,
      namespaceId: resolved.namespaceId,
      namespaceSlug: resolved.namespaceSlug,
      ...(resolved.spaceId ? { spaceId: resolved.spaceId } : {}),
      requestId: request.id,
      requestKey: request.key,
      status: request.status,
      reason: request.reason,
      age: fmt.age(
        Math.max(0, (Date.now() - Date.parse(request.created_at)) / 60_000),
      ),
      asker,
      hears: closed
        ? null
        : hearsOf(
            request,
            asker,
            [
              {
                kind: "unlisted_open",
                id: request.id,
                title: targetTitle,
              },
            ],
            viewerPersonId,
          ),
      opener: request.step_up?.opener ?? null,
      waitsOnReader: !closed && request.waits_on?.id === viewerPersonId,
      target: {
        title: targetTitle,
        href: targetHref,
        objectKey: targetKey,
        ...(space ? { space: space.name } : {}),
      },
      inboxHref: isReleased("inbox", released)
        ? inboxAddress(resolved.namespaceId).href
        : undefined,
      openInInboxHref: isReleased("inbox", released)
        ? inboxAddress(resolved.namespaceId, request.id).href
        : undefined,
      resolution: request.resolution,
      decidedAt: request.decided_at,
      time: request.decided_at ? fmt.time(request.decided_at) : "",
      released: [...released],
      navigation: {
        permissions: [...record.permissions],
        restrictedTo,
        spaces,
      },
    } satisfies ApprovalStepUpModel;
  }
  if (!resolved.spaceId || !space) return undefined;
  if (request.kind === "achievement") {
    const closed = request.status !== "pending";
    if (
      (!closed && !hasOp(request.step_up?.decisions ?? [], "confirm_goal")) ||
      (closed && !options.allowClosed)
    ) {
      return {
        kind: "redirect",
        href: requestLinkDestination(
          {
            id: request.id,
            namespace: {
              id: resolved.namespaceId,
              slug: resolved.namespaceSlug,
            },
            space,
          },
          new URLSearchParams(),
        ),
      };
    }
    let preview: GoalStepUpModel["preview"];
    let goalRevision: number | undefined;
    let goalTitle: string | undefined;
    let goalKey: string | undefined;
    const goal = request.target?.id;
    if (!goal) return undefined;
    if (!closed) {
      const goalRecord = await call(getGoal, {
        namespace: resolved.namespaceId,
        space: resolved.spaceId,
        goal,
      });
      goalRevision = goalRecord.revision;
      goalTitle = goalRecord.title;
      goalKey = goalRecord.key;
      try {
        await call(
          targetWrites.confirm_goal,
          {
            namespace: resolved.namespaceId,
            space: resolved.spaceId,
            goal,
            request: request.id,
          },
          { idempotencyKey: newIdempotencyKey() },
        );
      } catch (error) {
        if (
          !(error instanceof WebApiError) ||
          error.code !== "validation.failed"
        )
          throw error;
        preview = goalConfirmationPreview.parse(error.preview)[0];
      }
      if (!preview) return undefined;
    }
    const asker = askerOf(await getTranslations(), request, viewerPersonId);
    const fmt = formats(locale, timeZone);
    return {
      kind: "goal",
      hasReusableProof,
      changes: [],
      goal,
      goalRevision,
      preview,
      token,
      namespaceId: resolved.namespaceId,
      namespaceSlug: resolved.namespaceSlug,
      spaceId: resolved.spaceId,
      requestId: request.id,
      requestKey: request.key,
      status: request.status,
      reason: request.reason,
      age: fmt.age(
        Math.max(0, (Date.now() - Date.parse(request.created_at)) / 60000),
      ),
      asker,
      hears: closed
        ? null
        : hearsOf(
            request,
            asker,
            [
              {
                kind: "unlisted_open",
                id: request.id,
                title: goalTitle ?? request.target?.title ?? "",
              },
            ],
            viewerPersonId,
          ),
      opener: request.step_up?.opener ?? null,
      waitsOnReader: !closed && request.waits_on?.id === viewerPersonId,
      target: {
        title: goalTitle ?? request.target?.title ?? space.name,
        objectKey: goalKey ?? request.target?.key ?? undefined,
        space: space.name,
      },
      inboxHref: isReleased("inbox", released)
        ? inboxAddress(resolved.namespaceSlug).href
        : undefined,
      canNotYet: hasOp(request.decisions, "not_yet_goal"),
      resolution: request.resolution,
      decidedAt: request.decided_at,
      time: request.decided_at ? fmt.time(request.decided_at) : "",
      released: [...released],
      navigation: {
        permissions: [...record.permissions],
        restrictedTo,
        spaces,
      },
    };
  }
  if (isGoalDecision) {
    const closed = request.status !== "pending";
    const stepUpApprove = request.step_up?.decisions.find(
      (decision) => decision.operation === "approve_goal",
    );
    const approveDecision = request.decisions.find(
      (decision) => decision.operation === "approve_goal",
    );
    const declineDecision = request.decisions.find(
      (decision) => decision.operation === "decline_goal",
    );
    if (!options.allowClosed && (closed || !stepUpApprove)) {
      return {
        kind: "redirect",
        href: requestLinkDestination(
          {
            id: request.id,
            namespace: {
              id: resolved.namespaceId,
              slug: resolved.namespaceSlug,
            },
            space,
          },
          new URLSearchParams(),
        ),
      };
    }
    const goal = request.target?.id;
    if (!goal) return undefined;
    const proposal =
      request.words && "proposals" in request.words
        ? request.words.proposals[0]
        : undefined;
    const isGoalChange =
      Boolean(proposal && "rationale" in proposal) ||
      request.resolution?.drops_goal === true;
    const proposalVersion = request.target?.version ?? 1;
    const serverEdit =
      !closed && isGoalChange && proposal && "rationale" in proposal
        ? (request.step_up?.edit ?? undefined)
        : undefined;
    const baseRequiresStepUp = Boolean(approveDecision?.requires_step_up);
    const requiresStepUp = serverEdit
      ? serverEdit.review.requires_step_up
      : Boolean(
          stepUpApprove?.requires_step_up ?? approveDecision?.requires_step_up,
        );
    const canApprove =
      !closed && Boolean(approveDecision) && Boolean(stepUpApprove);
    const canDecline = !closed && Boolean(declineDecision);
    const readOnly = !closed && !canApprove && !canDecline;
    const isReversal = isGoalChange && request.asker?.kind === "person";
    const isDrop = closed
      ? request.resolution?.drops_goal === true
      : isGoalChange &&
        proposal !== undefined &&
        "preview" in proposal &&
        proposal.preview === null &&
        !("goal" in proposal && proposal.goal !== undefined);
    const t = await getTranslations();
    const asker = askerOf(t, request, viewerPersonId);
    const fmt = formats(locale, timeZone);
    const goalKey = request.target?.key ?? undefined;
    const goalTitle = request.target?.title ?? space.name;
    const targetHref =
      isReleased("goal_page", released) && goalKey
        ? webAddress(
            host.bases,
            routePath("goal", {
              namespace: resolved.namespaceSlug,
              space: space.slug,
              key: goalKey,
            }),
          ).href
        : undefined;
    let review: GoalDecisionStepUpModel["review"];
    let baseReview: GoalDecisionStepUpModel["baseReview"];
    let termsVersion: number | undefined;
    let carriedEdit: GoalEdits | undefined;
    let editHash: string | undefined;
    let editSource: GoalEditSource | undefined;
    let baseEditSource: GoalEditSource | undefined;
    if (!closed && isGoalChange && proposal && "rationale" in proposal) {
      termsVersion = proposal.base_version;
      const baseGoal =
        "goal" in proposal && proposal.goal && "terms" in proposal.goal
          ? proposal.goal
          : undefined;
      if (baseGoal) {
        editSource = goalEditSourceFromTerms(
          baseGoal.title ?? goalTitle,
          baseGoal.terms,
        );
        baseEditSource = editSource;
      }
      if (serverEdit) {
        const edits: GoalEdits = {};
        if (serverEdit.title !== null && serverEdit.title !== undefined)
          edits.title = serverEdit.title;
        if (serverEdit.outcome !== null && serverEdit.outcome !== undefined)
          edits.outcome = serverEdit.outcome;
        if ("constraints" in serverEdit && serverEdit.constraints !== undefined)
          edits.constraints = serverEdit.constraints;
        if (serverEdit.due !== null && serverEdit.due !== undefined)
          edits.due = serverEdit.due;
        if (serverEdit.cadence !== null && serverEdit.cadence !== undefined)
          edits.cadence = serverEdit.cadence;
        if ("budget" in serverEdit && serverEdit.budget !== undefined)
          edits.budget = serverEdit.budget;
        if (serverEdit.checks?.length) edits.checks = serverEdit.checks;
        if (serverEdit.remove?.length) edits.remove = serverEdit.remove;
        if (serverEdit.gates !== null && serverEdit.gates !== undefined)
          edits.gates = serverEdit.gates;
        carriedEdit = edits;
        editHash = serverEdit.review.edit_hash ?? undefined;
        if (serverEdit.review.terms) {
          editSource = goalEditSourceFromTerms(
            serverEdit.title ?? editSource?.title ?? goalTitle,
            serverEdit.review.terms,
          );
        }
      }
      const basePreview =
        "preview" in proposal && proposal.preview && baseGoal
          ? {
              ...proposal.preview,
              checks: baseGoal.terms.checks.map(({ id, key, state }) => ({
                id,
                key,
                state,
              })),
            }
          : null;
      const preview = serverEdit
        ? serverEdit.review.preview
          ? {
              health: serverEdit.review.preview.health,
              reason: serverEdit.review.preview.reason,
              checks:
                serverEdit.review.terms?.checks.map(({ id, key, state }) => ({
                  id,
                  key,
                  state,
                })) ?? [],
            }
          : null
        : basePreview;
      const proposedBy =
        !isReversal && request.asker?.kind === "agent"
          ? {
              agent: {
                id: request.asker.id,
                name: agentName(
                  t,
                  request.asker.name,
                  request.asker.sponsor,
                  viewerPersonId,
                ),
                vendor: request.asker.vendor,
              },
              for: request.asker.sponsor,
              at: request.created_at,
            }
          : undefined;
      const baseChange = {
        id: goal,
        title: goalTitle,
        version: proposalVersion,
        termsVersion: proposal.base_version,
        rationale: proposal.rationale,
        difference: proposal.difference,
        effects:
          "effects" in proposal && proposal.effects ? proposal.effects : [],
        preview: basePreview,
        proposed_by: proposedBy,
        freshSignIn: baseRequiresStepUp,
      };
      baseReview = {
        kind: "goal",
        change: baseChange,
      };
      review = serverEdit
        ? {
            kind: "goal",
            change: {
              ...baseChange,
              difference: serverEdit.review.difference,
              effects: serverEdit.review.effects,
              preview,
              freshSignIn: requiresStepUp,
            },
          }
        : baseReview;
    } else if (
      !closed &&
      !isGoalChange &&
      proposal &&
      "goal" in proposal &&
      proposal.goal &&
      "owner" in proposal.goal
    ) {
      editSource = goalEditSourceFromTerms(
        proposal.goal.title ?? goalTitle,
        proposal.goal.terms,
      );
      review = {
        kind: "goal-terms",
        owner: proposal.goal.owner,
        terms: proposal.goal.terms,
      };
      baseReview = review;
    }
    const members =
      !closed && canApprove && !isDrop && !isReversal && editSource
        ? await readEligibleMembers(resolved.namespaceId, resolved.spaceId)
        : undefined;
    return {
      kind: isGoalChange ? "goal-change" : "goal-proposal",
      hasReusableProof,
      changes: [],
      goal,
      proposalVersion,
      termsVersion,
      isDrop,
      isReversal,
      requiresStepUp,
      baseRequiresStepUp,
      hasCarriedEdit: Boolean(serverEdit),
      canApprove,
      canDecline,
      readOnly,
      edit: carriedEdit,
      editHash,
      editSource,
      baseEditSource,
      members,
      review,
      baseReview,
      token,
      namespaceId: resolved.namespaceId,
      namespaceSlug: resolved.namespaceSlug,
      spaceId: resolved.spaceId,
      requestId: request.id,
      requestKey: request.key,
      status: request.status,
      reason: request.reason,
      age: fmt.age(
        Math.max(0, (Date.now() - Date.parse(request.created_at)) / 60_000),
      ),
      asker,
      hears:
        closed || isReversal
          ? null
          : hearsOf(
              request,
              asker,
              [
                {
                  kind: "unlisted_open",
                  id: request.id,
                  title: goalTitle,
                },
              ],
              viewerPersonId,
            ),
      opener: request.step_up?.opener ?? null,
      waitsOnReader: !closed && request.waits_on?.id === viewerPersonId,
      target: {
        title: goalTitle,
        href: targetHref,
        objectKey: goalKey,
        space: space.name,
      },
      inboxHref: isReleased("inbox", released)
        ? inboxAddress(resolved.namespaceSlug, request.id).href
        : undefined,
      resolution: request.resolution,
      decidedAt: request.decided_at,
      time: request.decided_at ? fmt.time(request.decided_at) : "",
      released: [...released],
      navigation: {
        permissions: [...record.permissions],
        restrictedTo,
        spaces,
      },
    };
  }
  const rawBatch = hasPendingRules
    ? await readKnowledgeBatch(
        resolved.namespaceId,
        space,
        request,
        viewerPersonId,
        { includeHeldEdits: true },
      )
    : undefined;
  const linkNavigation: RouteNavigation = {
    namespace: resolved.namespaceSlug,
    namespaceId: resolved.namespaceId,
    released,
    permissions: new Set(record.permissions),
    restrictedTo,
    spaces,
  };
  const batch = await withKnowledgeEntryLinks(
    { id: resolved.namespaceId, slug: resolved.namespaceSlug },
    space,
    linkNavigation,
    rawBatch,
  );
  const openById = new Map(
    batch?.kind === "knowledge"
      ? batch.proposals
          .filter((item) => item.rule_change)
          .map((item) => [item.id, item])
      : [],
  );

  const stepUpApprove = (proposalId: string, hash: string) =>
    Boolean(
      request.step_up?.decisions.some(
        (decision) =>
          decision.operation === "approve_knowledge" &&
          decision.bound.proposal === proposalId &&
          decision.bound.hash === hash,
      ),
    );

  const closingId = legacyProposalId(request.proposals, request.resolution);
  const fmt = formats(locale, timeZone);
  const ageMinutes = Math.max(
    0,
    Math.floor((Date.now() - Date.parse(request.created_at)) / 60_000),
  );

  const targetUrl = webAddress(
    host.bases,
    routePath("knowledge", {
      namespace: resolved.namespaceSlug,
      space: space.slug,
    }),
  );
  if (request.key) targetUrl.searchParams.set("request", request.key);
  const targetHref = isReleased("space_pages", released)
    ? targetUrl.href
    : undefined;

  const editHref = (proposalId: string) => {
    if (!targetHref) return undefined;
    const url = new URL(targetHref);
    url.searchParams.set("view", "review");
    url.searchParams.set("edit", proposalId);
    return url.href;
  };

  const changes: RuleStepUpChange[] = displayedProposals.map((item) => {
    if (item.status === "pending") {
      if (!item.rule_change) {
        return {
          kind: "not_rule",
          id: item.id,
          title: requestAsTitle(item),
        };
      }
      const review = openById.get(item.id);
      if (!review) {
        return {
          kind: "unlisted_open",
          id: item.id,
          title: requestAsTitle(item),
        };
      }
      const isReversal = hasOp(item.decisions, "dismiss_knowledge");
      const canDecline =
        isReversal || hasOp(item.decisions, "decline_knowledge");
      const reviewMatchesHash = review.change.hash === item.hash;
      const canApprove =
        review.complete &&
        hasOp(item.decisions, "approve_knowledge") &&
        reviewMatchesHash &&
        stepUpApprove(item.id, item.hash);
      return {
        kind: "open",
        id: item.id,
        title: review.title || requestAsTitle(item),
        hash: item.hash,
        rationale: review.rationale,
        outdated:
          review.out_of_date || item.outdated === true || Boolean(review.unfit),
        isReversal,
        canApprove,
        canDecline,
        edited: item.edited === true,
        editHref:
          item.edited &&
          !item.outdated &&
          !review.out_of_date &&
          hasOp(item.decisions, "approve_knowledge")
            ? editHref(item.id)
            : undefined,
        proposal: review,
      };
    }

    const channel = proposalDecisionSource(
      item,
      closingId === item.id ? request.resolution : undefined,
    );
    return {
      kind: "decided",
      id: item.id,
      title: requestAsTitle(item),
      status: item.status,
      decidedBy:
        item.status === "stale" || item.status === "withdrawn"
          ? null
          : item.decided_by,
      decidedAt: item.decided_at,
      time: item.decided_at ? fmt.time(item.decided_at) : "",
      channel: channel?.channel ?? undefined,
      channel_code: channel?.channel_code,
      channel_values: channel?.channel_values,
    };
  });

  const asker = askerOf(await getTranslations(), request, viewerPersonId);
  return {
    kind: "rule",
    hasReusableProof,
    token,
    namespaceId: resolved.namespaceId,
    namespaceSlug: resolved.namespaceSlug,
    spaceId: resolved.spaceId,
    requestId: request.id,
    requestKey: request.key,
    status: request.status,
    reason: request.reason,
    age: fmt.age(ageMinutes),
    asker,
    hears: hearsOf(request, asker, changes, viewerPersonId),
    opener: request.step_up?.opener ?? null,
    waitsOnReader:
      request.status === "pending" &&
      Boolean(viewerPersonId) &&
      request.waits_on?.id === viewerPersonId,
    target: {
      title: request.target?.title ?? space.name,
      href: targetHref,
      objectKey: request.key ?? undefined,
      space: space.name,
    },
    inboxHref: isReleased("inbox", released)
      ? inboxAddress(resolved.namespaceSlug, request.id).href
      : undefined,
    ...(batch?.kind === "knowledge" && batch.entries
      ? { knowledgeEntries: batch.entries }
      : {}),
    changes,
    released: [...released],
    navigation: {
      permissions: [...record.permissions],
      restrictedTo,
      spaces,
    },
  };
}

export function requestLinkDestination(
  link: {
    id: string;
    namespace: { id: string; slug: string };
    space?: { slug: string } | null;
  },
  query: URLSearchParams,
): string {
  const scope = link.space && {
    namespace: link.namespace.slug,
    space: link.space.slug,
  };
  let target: URL;
  if (scope) {
    target = webAddress(
      host.bases,
      routePath("request", { ...scope, key: link.id }),
    );
  } else {
    target = webAddress(host.bases, routePath("inbox"));
    target.searchParams.set("namespace", link.namespace.id);
    target.searchParams.set("request", link.id);
  }
  return withPageQuery(
    host.bases.web,
    target.href,
    query,
    scope ? ["namespace", "request", "resume"] : ["resume"],
  );
}

export async function normalRequestHref(
  token: string,
  query: URLSearchParams,
): Promise<string | undefined> {
  const namespace = await pageNamespace();
  const link = await call(getLink, {
    namespace: namespace.slug,
    token,
    expect: "r",
  });
  if (link.kind !== "request") return undefined;
  return requestLinkDestination(link, query);
}
