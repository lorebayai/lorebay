"use client";

import { AgentMark } from "@lorebay/ui/agent-mark";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { CheckPip } from "@lorebay/ui/check-pips";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { DiffView } from "@lorebay/ui/diff-view";
import { Link } from "@lorebay/ui/link";
import { useId } from "react";
import { PaymentEvidence } from "../waiting-on-you/decision-view";
import { FrameWebBase } from "../../../../shell/app-frame";
import { ResultReview } from "../waiting-on-you/review-evidence";
import { verifiedStamp } from "../../outlines/task-live-view/result-panel";
import {
  allowedRouteHref,
  followRouteLink,
  viewStateKey,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import type { Person, StepUpQuestion, StepUpRequest } from "./model";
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
  const words =
    showKey && target.objectKey
      ? `${target.objectKey} · ${target.title}`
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
  showRequestKey = true,
  showTargetKey = true,
  navigation,
}: {
  request: StepUpRequest | StepUpQuestion;
  showOpening?: boolean;
  showRequestKey?: boolean;
  showTargetKey?: boolean;
  navigation: RouteNavigation;
}) {
  const { asker, age, openedFrom, requestKey, target } = request;

  return (
    <div className={css.provenance}>
      <div className={css.byline}>
        <span className={css.author}>
          {asker.kind === "agent" ? (
            <AgentMark
              name={asker.name}
              harness={asker.harness}
              tone={asker.tone}
            />
          ) : (
            <>
              <PersonMark person={asker} />
              <strong>{asker.name}</strong>
            </>
          )}
          {asker.kind === "agent" && <span>for {asker.sponsor}</span>}
        </span>
        {age && <span className={css.age}>· {age}</span>}
      </div>
      <p className={css.context}>
        {showRequestKey && requestKey && `${requestKey} · `}
        {showOpening && openedFrom && `Opened from ${openedFrom} · `}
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

export function ProofCheck({
  check,
  checked,
  mayCheck,
  disabled,
  onCheck,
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
}) {
  const label = useId();
  const passed = check.state === "passed" || checked;

  return (
    <li>
      <span className={css.checkMark} aria-hidden="true">
        <CheckPip state={passed ? "passed" : "says"} size="md" />
      </span>
      <div>
        <strong>
          {check.key} · {check.wording}
        </strong>
        <div className={css.checkDetails}>
          <div className={css.checkSource}>
            {check.state_line} · {check.source}
          </div>
          {"corroboration" in check && check.corroboration && (
            <p>{check.corroboration}</p>
          )}
          {check.evidence.map(({ label, href: address, attached }, index) => {
            const href = allowedRouteHref(
              base,
              navigation,
              address ?? undefined,
              undefined,
              { spaceId },
            );
            return (
              <div key={index}>
                {href ? (
                  <Link
                    href={href}
                    onClick={(event) => {
                      followRouteLink(event, href, navigation.onNavigate);
                    }}
                  >
                    {label}
                  </Link>
                ) : (
                  label
                )}
                {attached && <> · {attached}</>}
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
              disabled={
                disabled ||
                !check.evidence.some(
                  ({ href }) =>
                    !href ||
                    allowedRouteHref(base, navigation, href, undefined, {
                      spaceId,
                    }),
                )
              }
            >
              <CheckboxIndicator />
            </Checkbox>
            <span>Pass this check</span>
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
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

export function Evidence({
  request,
  base,
  navigation,
  passed,
  mayCheck,
  disabled,
  onCheck,
}: {
  request: StepUpRequest;
  base: string;
  navigation: RouteNavigation;
  passed: ReadonlySet<string>;
  mayCheck: boolean;
  disabled: boolean;
  onCheck: (id: string, checked: boolean) => void;
}) {
  const { subject, target } = request;
  switch (subject.kind) {
    case "goal":
      return (
        <>
          <ul className={css.checks} aria-label="Goal checks" role="list">
            {subject.preview.checks.map((check) => (
              <ProofCheck
                key={check.key}
                check={check}
                base={base}
                navigation={navigation}
                spaceId={target.spaceId}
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
            <section aria-label="Reported spend">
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
          target={target}
          navigation={navigation}
          focused
        />
      );
    case "removal":
      return (
        <>
          <div>
            <h2>Access and work</h2>
            {subject.access.map((line) => (
              <p key={line}>{line}</p>
            ))}
          </div>
          <div>
            <h2>What ends</h2>
            <Facts rows={subject.ends} twoColumns />
          </div>
          <div>
            <h2>Who takes over</h2>
            <p className={css.successor}>
              <PersonMark person={subject.successor} />
              <span>
                {subject.successor.name} · {subject.succession}
              </span>
            </p>
            <Facts rows={subject.takesOver} twoColumns />
          </div>
        </>
      );
    case "result":
      return (
        <FrameWebBase.Provider value={base}>
          <ResultReview
            review={subject.result}
            navigation={navigation}
            spaceId={target.spaceId}
            verifiedStamp={verifiedStamp}
          />
        </FrameWebBase.Provider>
      );
    case "goal-change":
      return (
        <>
          <h2>Check {subject.checkId}</h2>
          <p>
            Goal terms version {subject.termsVersion} · Proposal version{" "}
            {subject.version}
          </p>
          <p>Reworded · review it as making it easier</p>
          <Facts
            rows={[
              {
                id: "before",
                label: "Current check",
                value: `${subject.before.source === "owner" ? "Owner’s words" : "Inferred"} · ${subject.before.state}`,
              },
              {
                id: "after",
                label: "Proposed check",
                value: `${subject.after.source === "owner" ? "Owner’s words" : "Inferred"} · ${subject.after.state}`,
              },
            ]}
          />
          <ChangeWords
            before={subject.before.words}
            after={subject.after.words}
          />
          <p>{subject.effect}</p>
        </>
      );
    case "rule":
      return (
        <>
          <Facts
            rows={[
              { id: "placement", label: "Placement", value: subject.placement },
              ...(subject.similar?.length
                ? [
                    {
                      id: "similar",
                      label: "Similar entries",
                      value: subject.similar.join(" · "),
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
          <ul className={css.effects} aria-label="Effects">
            {subject.effects.map((effect) => (
              <li key={effect}>{effect}</li>
            ))}
          </ul>
        </>
      );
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
      evidence.map(({ href }) =>
        allowedRouteHref(base, navigation, href ?? undefined, undefined, {
          spaceId,
        }),
      ),
    ),
  );
}
