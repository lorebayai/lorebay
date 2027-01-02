"use client";

import { useTranslations } from "#translator";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { CheckPip } from "@lorebay/ui/check-pips";
import { Checkbox, CheckboxIndicator } from "@lorebay/ui/checkbox";
import { DiffView } from "@lorebay/ui/diff-view";
import { FactList } from "@lorebay/ui/fact-list";
import { useFormats } from "@lorebay/ui/format";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { DotValues, isolateValues, LtrValue } from "@lorebay/ui/ltr-value";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { SheetBand } from "@lorebay/ui/sheet-band";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Ellipsis } from "lucide-react";
import { useId, type ReactNode } from "react";
import { SheetDetails as SharedSheetDetails } from "../../../../shell/sheet-details";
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
  const words =
    showKey && target.objectKey ? (
      <DotValues
        values={[<LtrValue>{target.objectKey}</LtrValue>, target.title]}
      />
    ) : (
      target.title
    );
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

export function RuleActionsMenu({
  targetHref,
  inboxHref,
  navigation,
  className,
}: {
  targetHref?: string;
  inboxHref?: string;
  navigation: RouteNavigation;
  className?: string;
}) {
  const t = useTranslations();
  if (!inboxHref && !targetHref) return null;
  return (
    <Menu>
      <MenuTrigger
        render={
          <IconButton
            className={className}
            icon={Ellipsis}
            label={t("web.requestReview.shared.more")}
            size="sm"
          />
        }
      />
      <MenuContent align="end">
        {targetHref && (
          <MenuItem
            onSelect={() => {
              if (navigation.onNavigate) navigation.onNavigate(targetHref);
              else window.location.assign(targetHref);
            }}
          >
            {t("web.requestReview.shared.openRequest")}
          </MenuItem>
        )}
        {inboxHref && (
          <MenuItem
            onSelect={() => {
              if (navigation.onNavigate) navigation.onNavigate(inboxHref);
              else window.location.assign(inboxHref);
            }}
          >
            {t("web.requestReview.shared.openInInbox")}
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  );
}

export function Provenance({
  request,
  showRequestKey = true,
  showTargetKey = true,
  compactRule = false,
  compactWording = "asksForApproval",
  compactInline = false,
  showInlineMenu = true,
  hideAskerPrefix = false,
  inboxHref,
  navigation,
}: {
  request: Pick<
    StepUpRequest | StepUpQuestion,
    "asker" | "age" | "requestKey" | "target"
  >;
  showRequestKey?: boolean;
  showTargetKey?: boolean;
  /** Draws the compact asker header, moving key, link and age into Details. */
  compactRule?: boolean;
  compactWording?: "asksForApproval" | "asks" | "hasBeenTold";
  /** Uses a 28 px square and single inline line matching the approved Inbox question header. */
  compactInline?: boolean;
  /** Renders the overflow menu inside the card header when true. */
  showInlineMenu?: boolean;
  /** Omits "{asker} asks" for reversing changes where the server note replaces the proposer. */
  hideAskerPrefix?: boolean;
  inboxHref?: string;
  navigation: RouteNavigation;
}) {
  const t = useTranslations();
  const { asker, age, requestKey, target } = request;
  const identity = (
    <span className={css.author}>
      {asker.kind === "agent" ? (
        <AgentMark
          name={asker.name}
          bareName={asker.bareName}
          harness={asker.harness}
          tone={asker.tone}
          badge="corner"
        />
      ) : (
        <>
          <PersonMark person={asker} />
          <strong>{asker.name}</strong>
        </>
      )}
    </span>
  );

  if (compactRule) {
    return (
      <div className={css.whoCompact} data-inline={compactInline || undefined}>
        {asker.kind === "agent" ? (
          <AgentMark
            name={asker.name}
            bareName={asker.bareName}
            harness={asker.harness}
            tone={asker.tone}
            badge="corner"
            size={compactInline ? "sm" : "lg"}
            className={compactInline ? css.whoCompactTile : undefined}
            hideName
          />
        ) : (
          <PersonMark person={asker} />
        )}
        <div
          className={css.whoCompactText}
          data-inline={compactInline || undefined}
        >
          <p className={css.contextCompact}>
            {t.rich(
              compactWording === "hasBeenTold"
                ? "web.requestReview.shared.hasBeenTold"
                : compactWording === "asks"
                  ? "web.requestReview.shared.asks"
                  : "web.requestReview.shared.asksForApproval",
              {
                who: () => <strong dir="auto">{asker.name}</strong>,
              },
            )}
          </p>
          {target.space && (
            <span className={css.spaceLine}>
              <bdi>{target.space}</bdi>
            </span>
          )}
        </div>
        {showInlineMenu && (
          <RuleActionsMenu
            className={css.whoCompactMore}
            targetHref={target.href}
            inboxHref={inboxHref}
            navigation={navigation}
          />
        )}
      </div>
    );
  }

  const hasTarget = Boolean(
    target.title || (showTargetKey && target.objectKey),
  );

  return (
    <div className={css.who}>
      <p className={css.context}>
        {!hideAskerPrefix &&
          t.rich("web.requestReview.shared.asks", {
            who: () => identity,
          })}
        {!hideAskerPrefix && showRequestKey && requestKey && " · "}
        {showRequestKey && requestKey && <LtrValue>{requestKey}</LtrValue>}
        {(!hideAskerPrefix || (showRequestKey && requestKey)) &&
          target.space &&
          target.space !== target.title &&
          " · "}
        {target.space && target.space !== target.title && (
          <bdi>{target.space}</bdi>
        )}
        {hasTarget &&
          (!hideAskerPrefix ||
            (showRequestKey && requestKey) ||
            (target.space && target.space !== target.title)) &&
          " · "}
        {hasTarget && (
          <TargetLink
            target={target}
            showKey={showTargetKey}
            navigation={navigation}
          />
        )}
      </p>
      {age && (
        <span className={css.age}>
          <bdi>{age}</bdi>
        </span>
      )}
    </div>
  );
}

/** A sheet's last row, for what a decision doesn't turn on. */
export function SheetDetails({
  label,
  phone = false,
  inPlace = false,
  phoneLabel,
  backLabel,
  defaultOpen,
  open,
  onOpenChange,
  children,
}: {
  label?: string;
  phone?: boolean;
  /** Keeps the disclosure inline at every width instead of opening a second phone sheet. */
  inPlace?: boolean;
  phoneLabel?: string;
  backLabel?: string;
  defaultOpen?: boolean;
  open?: boolean;
  onOpenChange?: (open: boolean) => void;
  children?: ReactNode;
}) {
  const t = useTranslations();
  if (!children) return null;
  const fallback = label ?? t("web.requestReview.shared.details");
  return (
    <SharedSheetDetails
      phone={inPlace ? false : phone}
      label={fallback}
      phoneLabel={phoneLabel ?? fallback}
      backLabel={backLabel ?? t("web.requestReview.shared.backToInbox")}
      defaultOpen={defaultOpen}
      open={open}
      onOpenChange={onOpenChange}
    >
      {children}
    </SharedSheetDetails>
  );
}

type Subject = StepUpRequest["subject"];
type GoalCheck = Extract<
  Subject,
  { kind: "goal" }
>["preview"]["checks"][number];

function ChangeWords({ before, after }: { before: string; after: string }) {
  return (
    <DiffView
      path=""
      title=""
      headingLevel={3}
      header="legend"
      surface="embedded"
      context="full"
      changes={[{ byline: null, body: { before, after } }]}
    />
  );
}

export function proofSource(
  base: string,
  navigation: RouteNavigation,
  spaceId: string | undefined,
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

function Rows({
  rows,
}: {
  rows: readonly { id: string; label: string; value: string }[];
}) {
  return (
    <FactList
      variant="sheet"
      facts={rows.map(({ id, label, value }) => ({
        id,
        label,
        value: <span dir="auto">{isolateValues(value)}</span>,
      }))}
    />
  );
}

/** What a request asks about, down to the sheet's Details row. */
export function Evidence({
  request,
  phone,
  base,
  navigation,
  passed,
  mayCheck,
  disabled,
  onCheck,
  why,
  details,
}: {
  request: StepUpRequest;
  phone: boolean;
  base: string;
  navigation: RouteNavigation;
  passed: ReadonlySet<string>;
  mayCheck: boolean;
  disabled: boolean;
  onCheck: (id: string, checked: boolean) => void;
  /** The asker's reason, drawn after what changes. */
  why?: ReactNode;
  details?: ReactNode;
}) {
  const t = useTranslations();
  const format = useFormats();
  const { subject, target } = request;
  const { spaceId, section } = target;
  const last = <SheetDetails>{details}</SheetDetails>;
  switch (subject.kind) {
    case "goal":
      if (!spaceId) return null;
      return (
        <>
          <SheetBand>
            {subject.preview.effects.map((effect, index) => (
              <p key={index}>{effect}</p>
            ))}
          </SheetBand>
          {why}
          <ul
            className={css.checks}
            aria-label={t("web.stepUpView.stepUpView.goalChecks")}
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
          {!!subject.preview.spend.length && (
            <section aria-label={t("web.stepUpView.stepUpView.reportedSpend")}>
              {subject.preview.spend.map((line, index) => (
                <p key={index} className={css.policy}>
                  {line}
                </p>
              ))}
            </section>
          )}
          {last}
        </>
      );
    case "gate":
      return (
        <>
          <SheetBand>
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
          </SheetBand>
          {why}
          {last}
        </>
      );
    case "removal":
      return (
        <>
          <SheetBand>
            <h2>{t("web.stepUpView.stepUpView.accessAndWork")}</h2>
            {subject.access.map((line) => (
              <p key={line}>{line}</p>
            ))}
          </SheetBand>
          {why}
          <div>
            <h2>{t("web.stepUpView.stepUpView.whatEnds")}</h2>
            <Rows rows={subject.ends} />
          </div>
          <div>
            <h2>{t("web.stepUpView.stepUpView.whoTakesOver")}</h2>
            <Rows rows={subject.takesOver} />
            <p className={css.policy}>{subject.succession}</p>
          </div>
          {last}
        </>
      );
    case "result":
      if (!spaceId) return null;
      return (
        <>
          <FrameWebBase.Provider value={base}>
            <ResultReview
              review={subject.result}
              phone={phone}
              navigation={navigation}
              spaceId={spaceId}
              headingLevel={2}
              sheet={{ why }}
            />
          </FrameWebBase.Provider>
          {last}
        </>
      );
    case "goal-change": {
      const current = goalChangeFor(request);
      return (
        <>
          {current ? (
            <GoalProposal
              review={current.review}
              headingLevel={2}
              sheet={{ why, claim: request.claim }}
            />
          ) : (
            why
          )}
          {last}
        </>
      );
    }
    case "rule": {
      const current = ruleReviewFor(request);
      if (current && spaceId)
        return (
          <FrameWebBase.Provider value={base}>
            <KnowledgeProposal
              navigation={navigation}
              spaceId={spaceId}
              spaceName={target.space}
              phone={phone}
              proposal={current.proposal}
              entries={current.knowledge.review.entries}
              around={{ why: request.claim }}
              sheet={{ why, details }}
              headingLevel={2}
            />
          </FrameWebBase.Provider>
        );
      return (
        <>
          <SheetBand>
            <h2>{target.title}</h2>
            <ChangeWords
              before={subject.change.before}
              after={subject.change.after}
            />
          </SheetBand>
          {why}
          <Rows
            rows={[
              {
                id: "placement",
                label: t("web.stepUpView.stepUpView.placement"),
                value: subject.placement,
              },
              ...(subject.similar?.length
                ? [
                    {
                      id: "similar",
                      label: t("web.stepUpView.stepUpView.similarEntries"),
                      value: format.list(subject.similar, "dot"),
                    },
                  ]
                : []),
            ]}
          />
          <ul
            className={css.effects}
            aria-label={t("web.stepUpView.stepUpView.effects")}
          >
            {subject.effects.map((effect) => (
              <li key={effect}>{effect}</li>
            ))}
          </ul>
          {last}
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
