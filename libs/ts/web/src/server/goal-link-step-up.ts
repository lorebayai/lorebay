import "server-only";

import { host } from "@host";
import { formats } from "@lorebay/ui/format";
import { getLocale } from "next-intl/server";
import { getSpaceFile } from "../api/files";
import { goalConfirmationPreview } from "../api/goal-confirmation";
import {
  getGoalPage,
  hasGoalBackedWait,
  type GoalReadCheck,
} from "../api/goals";
import { targetWrites } from "../api/inbox-decisions";
import { getLink } from "../api/keys";
import { getNamespace } from "../api/namespaces";
import { previewPartUrl } from "../api/previews";
import { isReleased } from "../capabilities";
import { routePath } from "../routes";
import { inboxAddress } from "../next/pages/notice-namespace";
import { newIdempotencyKey } from "../shell/action-result";
import type {
  GoalCheckCredit,
  GoalStepUpModel,
  RuleStepUpAsker,
} from "../views/spaces/requests/step-up/rule-step-up-model";
import { initials } from "../views/people/members/model";
import { webAddress } from "./address";
import { call, WebApiError } from "./caller";
import { readReleasedSurfaces } from "./discovery";
import { readFrameTimeZone } from "./frame";
import { pageNamespace } from "./namespace";
import { loadSinglePreview } from "./preview-grants";
import { refusesSignIn } from "./session";
import { readSpace } from "./space";

export function goalLinkStepUpReleased(released: ReadonlySet<string>) {
  return (
    !isReleased("achievement_requests", released) &&
    isReleased("step_up", released) &&
    isReleased("short_links", released)
  );
}

export async function resolveGoalShortLink(
  token: string,
  released: ReadonlySet<string>,
  offerJoin: boolean,
) {
  const namespace = await pageNamespace();
  const link = await call(getLink, {
    namespace: namespace.id,
    token,
    expect: "g",
    offer_join:
      offerJoin &&
      (isReleased("namespace_page", released) ||
        isReleased("space_pages", released))
        ? true
        : undefined,
  });
  if (link.kind === "space" && link.join_offer)
    return { kind: "join" } as const;
  if (link.kind !== "goal" || !link.space) return undefined;
  const space = await readSpace(link.namespace.id, link.space.id);
  return {
    kind: "goal" as const,
    input: { namespace: link.namespace.id, space: space.id, goal: link.id },
    namespaceSlug: link.namespace.slug,
    space,
    href: isReleased("goal_page", released)
      ? webAddress(
          host.bases,
          routePath("goal", {
            namespace: link.namespace.slug,
            space: space.slug,
            key: link.key,
          }),
        ).href
      : undefined,
  };
}

export async function resolveGoalDecisionLink(token: string) {
  const released = await readReleasedSurfaces();
  if (!goalLinkStepUpReleased(released)) return undefined;
  const link = await resolveGoalShortLink(token, released, false);
  return link?.kind === "goal" ? link : undefined;
}

type GoalLink = NonNullable<
  Awaited<ReturnType<typeof resolveGoalDecisionLink>>
>;

function creditOf(
  finding: GoalReadCheck["findings"][number] | undefined,
  reader: string,
): GoalCheckCredit | undefined {
  if (!finding) return undefined;
  const { by, token, sponsor, vendor } = finding.source;
  const file = finding.evidence?.file;
  if (!token && !sponsor && !vendor)
    return by.id === reader ? { kind: "you" } : { kind: "verifier", ...by };
  if (file && !file.removed)
    return { kind: "proof", id: file.id, name: file.name };
  return { kind: "verifier", ...(token ?? by) };
}

function claimantOf(
  source: GoalReadCheck["findings"][number]["source"],
): RuleStepUpAsker {
  const { by, sponsor, token, vendor } = source;
  if (!token && sponsor) {
    return {
      kind: "agent",
      name: by.name,
      sponsorName: sponsor.name,
      harness: vendor ?? undefined,
    };
  }
  const name = (token ?? by).name;
  return { kind: "person", name, initials: initials(name) };
}

async function claimFilePreview(link: GoalLink, file: string) {
  const { namespace, space } = link.input;
  try {
    const record = await call(getSpaceFile, { namespace, space, file });
    if (!("version_id" in record) || !record.version_id) return undefined;
    const preview = await loadSinglePreview({
      namespaceId: namespace,
      spaceId: space,
      fileId: file,
      versionId: record.version_id,
      needsGrant: true,
    });
    if (
      preview.kind === "grant" &&
      preview.grant.preview.renditions.some(
        ({ kind, state }) => kind === "still" && state === "ready",
      )
    )
      return {
        src: previewPartUrl(preview.grant.address, "still/960"),
        token: preview.grant.token,
      };
  } catch (error) {
    if (!(error instanceof WebApiError) || refusesSignIn(error)) throw error;
  }
}

async function readPreview(input: GoalLink["input"]) {
  try {
    await call(targetWrites.confirm_goal, input, {
      idempotencyKey: newIdempotencyKey(),
      channel: "step-up",
    });
  } catch (error) {
    if (error instanceof WebApiError && error.code === "validation.failed")
      return error.preview
        ? goalConfirmationPreview.parse(error.preview)[0]
        : undefined;
    if (
      error instanceof WebApiError &&
      (error.status === 403 || error.status === 409)
    )
      return undefined;
    throw error;
  }
}

export async function readGoalLinkStepUp(
  token: string,
  link: GoalLink,
  released: ReadonlySet<string>,
  allowClosed: boolean,
): Promise<GoalStepUpModel | undefined> {
  const sourceNamespace = await pageNamespace();
  const [goal, namespace] = await Promise.all([
    call(getGoalPage, link.input),
    sourceNamespace.id === link.input.namespace
      ? sourceNamespace
      : call(getNamespace, { namespace: link.input.namespace }),
  ]);
  const reader = namespace.person_id;
  if (!reader || goal.owner.id !== reader || goal.kind !== "finite")
    return undefined;
  const confirmation = goal.confirmation;
  const waiting = goal.state === "active" && hasGoalBackedWait(goal);
  if (!waiting && !allowClosed) return undefined;

  const [preview, locale, timeZone] = await Promise.all([
    waiting ? readPreview(link.input) : undefined,
    getLocale(),
    readFrameTimeZone(),
  ]);
  if (waiting && !preview && !allowClosed) return undefined;
  const notYet =
    confirmation && "not_yet" in confirmation
      ? confirmation.not_yet
      : undefined;
  const fmt = formats(locale, timeZone);
  const now = Date.now();
  const decidedAt = notYet?.at ?? goal.finished?.at ?? null;
  const pursuer = goal.pursuer;
  const receipt =
    goal.state === "achieved"
      ? { kind: "confirmed" as const }
      : notYet
        ? {
            kind: "notYet" as const,
            date:
              fmt.isoDay(notYet.at) === fmt.isoDay(now)
                ? undefined
                : fmt.date(notYet.at, now),
          }
        : undefined;

  const credits: Record<string, GoalCheckCredit> = {};
  const claimants: Record<string, RuleStepUpAsker> = {};
  const fileEvidence = Object.fromEntries(
    await Promise.all(
      (preview && preview.revision <= goal.revision ? goal.checks : []).flatMap(
        (check) => {
          const finding = check.findings.find(
            ({ id }) => check.state_finding === id,
          );
          const credit = creditOf(finding, reader);
          if (credit) credits[check.key] = credit;
          const file = finding?.evidence?.file;
          const claimed = preview?.checks.find(
            ({ key, state }) => key === check.key && state === "claimed_pass",
          );
          if (claimed && finding)
            claimants[check.key] = claimantOf(finding.source);
          if (
            !file?.short_link ||
            file.removed ||
            !claimed?.evidence.some(({ url }) => url === file.short_link)
          )
            return [];
          const href = file.short_link;
          return [
            (isReleased("previews", released)
              ? claimFilePreview(link, file.id)
              : Promise.resolve(undefined)
            ).then(
              (still) => [check.key, { name: file.name, href, still }] as const,
            ),
          ];
        },
      ),
    ),
  );

  const spend = goal.spend;
  const spendDetails =
    spend.budget || spend.total || spend.other_units.length
      ? [
          spend.words,
          ...(spend.budget ? spend.other_units.map(({ words }) => words) : []),
          ...(spend.bounds
            ? [spend.bounds.words, spend.bounds.stop_route]
            : []),
        ]
      : [];
  return {
    kind: "goal",
    goalLink: {
      ownerName: goal.owner.name,
      checkNoLongerPasses:
        goal.state === "active" &&
        !preview &&
        goal.checks.some(
          ({ state }) => state === "failed" || state === "not_checked",
        ),
      credits,
      claimants,
      spendDetails,
      fileEvidence,
      receipt,
      recoveryHref: isReleased("recovery", released)
        ? webAddress(host.bases, routePath("forgot_password")).href
        : undefined,
    },
    token,
    namespaceId: link.input.namespace,
    namespaceSlug: link.namespaceSlug,
    spaceId: link.input.space,
    goal: goal.id,
    goalRevision: goal.revision,
    preview,
    requestKey: null,
    status: preview
      ? "pending"
      : receipt?.kind === "confirmed"
        ? "approved"
        : receipt
          ? "rejected"
          : "stale",
    reason: notYet?.reason,
    age: "",
    asker: pursuer
      ? {
          kind: "agent",
          name: pursuer.agent.name,
          bareName: pursuer.agent.name,
          sponsorName: pursuer.sponsor.name,
          harness: pursuer.agent.vendor,
        }
      : {
          kind: "person",
          name: goal.owner.name,
          initials: initials(goal.owner.name),
        },
    hears: null,
    opener: null,
    waitsOnReader: Boolean(preview),
    target: { title: goal.title, href: link.href, space: link.space.name },
    inboxHref: isReleased("inbox", released)
      ? inboxAddress(link.namespaceSlug).href
      : undefined,
    released: [...released],
    navigation: {
      permissions: [...namespace.permissions],
      restrictedTo: null,
      spaces: [
        {
          id: link.input.space,
          href: routePath("space", {
            namespace: link.namespaceSlug,
            space: link.space.slug,
          }),
          lead: link.space.role === "owner" || link.space.role === "admin",
        },
      ],
    },
    hasReusableProof: false,
    changes: [],
    canNotYet: Boolean(preview),
    resolution: null,
    decidedAt,
    time: decidedAt ? fmt.time(decidedAt) : "",
  };
}

export async function rereadGoalLinkStepUp(token: string) {
  const released = await readReleasedSurfaces();
  if (!goalLinkStepUpReleased(released)) return undefined;
  const link = await resolveGoalShortLink(token, released, false);
  if (link?.kind !== "goal") return undefined;
  return readGoalLinkStepUp(token, link, released, true);
}
