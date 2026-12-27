"use client";

import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { CheckPip } from "@lorebay/ui/check-pips";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { DiffView } from "@lorebay/ui/diff-view";
import { useFormats } from "@lorebay/ui/format";
import { Link } from "@lorebay/ui/link";
import { isolateValues } from "@lorebay/ui/ltr-value";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useId } from "react";
import { PaymentEvidence } from "../waiting-on-you/decision-view";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  GoalProposal,
  KnowledgeProposal,
  ResultReview,
  TermWords,
} from "../waiting-on-you/review-evidence";
import {
  allowedRouteHref,
  allowedSourceHref,
  followRouteLink,
  viewStateKey,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import type {
  GoalConfirmation,
  GoalEvidence,
} from "../../../../api/goal-confirmation";
import {
  goalChangeFor,
  ruleReviewFor,
  type Person,
  type StepUpQuestion,
  type StepUpRequest,
} from "./model";
import { keepTogether } from "../../space-words";
import css from "./step-up.module.css";

export function PersonMark({ person }: { person: Person }) {
  return (
    <Avatar size="sm" aria-hidden="true">
      <AvatarFallback>{person.initials}</AvatarFallback>
    </Avatar>
  );
}

export function TargetLink({
  target,
  showKey = true,
  navigation,
}: {
  target: StepUpRequest["target"];
  showKey?: boolean;
  navigation: RouteNavigation;
}) {
  const format = useFormats();
  const words =
    showKey && target.objectKey
      ? format.list([target.objectKey, target.title], "dot")
      : target.title;
  const href = target.href;
  return href ? (
    <Link
      href={href}
      onClick={(event) => {
        followRouteLink(event, href, navigation.onNavigate);
      }}
    >
      {words}
    </Link>
  ) : (
    words
  );
}

export function Provenance({
  request,
  showOpening,
  openingLine,
  showRequestKey = true,
  showTargetKey = true,
  navigation,
}: {
  request: Pick<
    StepUpRequest | StepUpQuestion,
    "asker" | "age" | "openedFrom" | "requestKey" | "target"
  >;
  showOpening?: boolean;
  openingLine?: string;
  showRequestKey?: boolean;
  showTargetKey?: boolean;
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  const { asker, age, openedFrom, requestKey, target } = request;

  return (
    <div className={css.provenance}>
      <div className={css.byline}>
        <span className={css.author}>
          {asker.kind === "agent" ? (
            <AgentMark
              name={asker.name}
              bareName={asker.bareName}
              harness={asker.harness}
              tone={asker.tone}
            />
          ) : (
            <>
              <PersonMark person={asker} />
              <strong>{asker.name}</strong>
            </>
          )}
        </span>
        {age && (
          <span className={css.age}>
            · <bdi>{age}</bdi>
          </span>
        )}
      </div>
      <p className={css.context}>
        {showRequestKey && requestKey && `${requestKey} · `}
        {showOpening &&
          (openingLine
            ? `${openingLine} · `
            : openedFrom &&
              `${t("web.requestReview.shared.openedFrom", { from: openedFrom })} · `)}
        {target.space && target.space !== target.title && `${target.space} · `}
        <TargetLink
          target={target}
          showKey={showTargetKey}
          navigation={navigation}
        />
      </p>
    </div>
  );
}

type Subject = StepUpRequest["subject"];
type GoalCheck = Extract<
  Subject,
  { kind: "goal" }
>["preview"]["checks"][number];

function ChangeWords({ before, after }: { before: string; after: string }) {
  return (
    <div className={css.ruleWords}>
      <DiffView
        path=""
        title=""
        headingLevel={3}
        header="legend"
        surface="embedded"
        context="full"
        changes={[{ byline: null, body: { before, after } }]}
      />
    </div>
  );
}

function proofSource(
  base: string,
  navigation: RouteNavigation,
  spaceId: string,
  address: string | null,
) {
  const local = allowedRouteHref(
    base,
    navigation,
    address ?? undefined,
    undefined,
    { spaceId },
  );
  if (local) return { href: local, local: true };
  const href = allowedSourceHref(
    base,
    navigation,
    address ?? undefined,
    undefined,
    { spaceId },
  );
  if (href) return { href, local: false };
}

function proofEvidence(
  base: string,
  navigation: RouteNavigation,
  spaceId: string,
  evidence: GoalEvidence,
) {
  const link = proofSource(base, navigation, spaceId, evidence.url);
  return { ...evidence, link, eligible: evidence.url === null || !!link };
}

export function ProofCheck({
  check,
  checked,
  mayCheck,
  disabled,
  onCheck,
  words,
  base,
  navigation,
  spaceId,
}: {
  base: string;
  navigation: RouteNavigation;
  spaceId: string;
  check: GoalCheck;
  checked: boolean;
  mayCheck: boolean;
  disabled: boolean;
  onCheck: (checked: boolean) => void;
  words?: { passed: string; claimed: string; missing: string; pass: string };
}) {
  const t = useTranslations();
  const labels = words ?? {
    passed: t("web.requestReview.shared.passed"),
    claimed: t("web.requestReview.shared.claimed"),
    missing: t("web.requestReview.shared.missingEvidence"),
    pass: t("web.requestReview.shared.pass"),
  };
  const label = useId();
  const evidence = check.evidence.map((item) =>
    proofEvidence(base, navigation, spaceId, item),
  );
  const eligible = evidence.some((item) => item.eligible);
  const passed = check.state === "passed" || (eligible && checked);

  return (
    <li>
      <span className={css.checkMark} aria-hidden="true">
        <CheckPip state={passed ? "passed" : "says"} size="md" />
      </span>
      <div>
        <strong>
          {check.key} · <TermWords value={check.wording} />
          <VisuallyHidden>
            {passed ? labels.passed : labels.claimed}
          </VisuallyHidden>
        </strong>
        <div className={css.checkDetails}>
          <div className={css.checkSource}>
            <bdi>{keepTogether(check.state_line)}</bdi>
            {"\u00a0·\u00a0"}
            <bdi>{keepTogether(check.source)}</bdi>
          </div>
          {"corroboration" in check && check.corroboration && (
            <p dir="auto">{check.corroboration}</p>
          )}
          {!evidence.length && <div>{labels.missing}</div>}
          {evidence.map(({ label, link, attached }, index) => {
            return (
              <div key={index}>
                {link ? (
                  <Link
                    href={link.href}
                    onClick={
                      link.local
                        ? (event) => {
                            followRouteLink(
                              event,
                              link.href,
                              navigation.onNavigate,
                            );
                          }
                        : undefined
                    }
                  >
                    <bdi>{label}</bdi>
                  </Link>
                ) : (
                  <bdi>{label}</bdi>
                )}
                {attached && (
                  <>
                    {"\u00a0·\u00a0"}
                    <bdi>{keepTogether(attached)}</bdi>
                  </>
                )}
              </div>
            );
          })}
        </div>
        {check.state === "claimed_pass" && mayCheck && (
          <label className={css.pass} id={label}>
            <Checkbox
              checked={checked}
              onCheckedChange={(value) => {
                onCheck(value === true);
              }}
              aria-labelledby={label}
              data-proof-check={check.key}
              disabled={disabled || !eligible}
            >
              <CheckboxIndicator />
            </Checkbox>
            <span>{labels.pass}</span>
          </label>
        )}
      </div>
    </li>
  );
}

function Facts({
  rows,
  twoColumns,
}: {
  rows: readonly { id: string; label: string; value: string }[];
  twoColumns?: boolean;
}) {
  return (
    <dl className={css.facts} data-two-columns={twoColumns || undefined}>
      {rows.map(({ id, label, value }) => (
        <div key={id}>
          <dt>{label}</dt>
          <dd dir="auto">{isolateValues(value)}</dd>
        </div>
      ))}
    </dl>
  );
}

export function Evidence({
  request,
  phone,
  base,
  navigation,
  passed,
  mayCheck,
  disabled,
  onCheck,
}: {
  request: StepUpRequest;
  phone: boolean;
  base: string;
  navigation: RouteNavigation;
  passed: ReadonlySet<string>;
  mayCheck: boolean;
  disabled: boolean;
  onCheck: (id: string, checked: boolean) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const { subject, target } = request;
  const { spaceId, section } = target;
  switch (subject.kind) {
    case "goal":
      if (!spaceId) return null;
      return (
        <>
          <ul
            className={css.checks}
            aria-label={t("web.requestPages.stepUpView.goalChecks")}
            role="list"
          >
            {subject.preview.checks.map((check) => (
              <ProofCheck
                key={check.key}
                check={check}
                base={base}
                navigation={navigation}
                spaceId={spaceId}
                checked={passed.has(check.key)}
                mayCheck={mayCheck}
                disabled={disabled}
                onCheck={(checked) => {
                  onCheck(check.key, checked);
                }}
              />
            ))}
          </ul>
          {subject.preview.effects.map((effect, index) => (
            <p key={index}>{effect}</p>
          ))}
          {!!subject.preview.spend.length && (
            <section
              aria-label={t("web.requestPages.stepUpView.reportedSpend")}
            >
              {subject.preview.spend.map((line, index) => (
                <p key={index} className={css.policy}>
                  {line}
                </p>
              ))}
            </section>
          )}
        </>
      );
    case "gate":
      return (
        <PaymentEvidence
          amount={subject.amount}
          payee={subject.payee}
          period={subject.period}
          gate={subject.gate}
          target={
            spaceId && section ? { ...target, spaceId, section } : undefined
          }
          navigation={navigation}
          focused
        />
      );
    case "removal":
      return (
        <>
          <div>
            <h2>{t("web.requestPages.stepUpView.accessAndWork")}</h2>
            {subject.access.map((line) => (
              <p key={line}>{line}</p>
            ))}
          </div>
          <div>
            <h2>{t("web.requestPages.stepUpView.whatEnds")}</h2>
            <Facts rows={subject.ends} twoColumns />
          </div>
          <div>
            <h2>{t("web.requestPages.stepUpView.whoTakesOver")}</h2>
            <p className={css.successor}>
              <PersonMark person={subject.successor} />
              <span>
                {format.list(
                  [subject.successor.name, subject.succession],
                  "dot",
                )}
              </span>
            </p>
            <Facts rows={subject.takesOver} twoColumns />
          </div>
        </>
      );
    case "result":
      if (!spaceId) return null;
      return (
        <FrameWebBase.Provider value={base}>
          <ResultReview
            review={subject.result}
            phone={phone}
            navigation={navigation}
            spaceId={spaceId}
            headingLevel={2}
          />
        </FrameWebBase.Provider>
      );
    case "goal-change": {
      const current = goalChangeFor(request);
      return current ? (
        <GoalProposal review={current.review} headingLevel={2} />
      ) : null;
    }
    case "rule": {
      const current = ruleReviewFor(request);
      if (current && spaceId)
        return (
          <FrameWebBase.Provider value={base}>
            <KnowledgeProposal
              navigation={navigation}
              spaceId={spaceId}
              phone={phone}
              proposal={current.proposal}
              entries={current.knowledge.review.entries}
              around={{ why: request.claim }}
              headingLevel={2}
            />
          </FrameWebBase.Provider>
        );
      return (
        <>
          <Facts
            rows={[
              {
                id: "placement",
                label: t("web.requestPages.stepUpView.placement"),
                value: subject.placement,
              },
              ...(subject.similar?.length
                ? [
                    {
                      id: "similar",
                      label: t("web.requestPages.stepUpView.similarEntries"),
                      value: format.list(subject.similar, "dot"),
                    },
                  ]
                : []),
            ]}
          />
          <div className={css.rule}>
            <h2>{target.title}</h2>
            <ChangeWords
              before={subject.change.before}
              after={subject.change.after}
            />
          </div>
          <ul
            className={css.effects}
            aria-label={t("web.requestPages.stepUpView.effects")}
          >
            {subject.effects.map((effect) => (
              <li key={effect}>{effect}</li>
            ))}
          </ul>
        </>
      );
    }
  }
}

export function goalProofAccessKey(
  base: string,
  navigation: RouteNavigation,
  spaceId: string,
  preview: GoalConfirmation,
) {
  return viewStateKey(
    ...preview.checks.flatMap(({ evidence }) =>
      evidence.map((item) => {
        const { link, eligible } = proofEvidence(
          base,
          navigation,
          spaceId,
          item,
        );
        return viewStateKey(link?.href, eligible);
      }),
    ),
  );
}
