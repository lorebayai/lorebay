import { personInitials } from "@lorebay/ui/person-initials";
import {
  OutcomeLine as WriteLine,
  type WriteOutcome,
} from "@lorebay/ui/outcome-line";
import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { followRouteLink } from "../../../shell/route-navigation";
import { needsStepUp, type Request } from "../../spaces/requests/request";
import { AgentFace as SharedAgentFace } from "@lorebay/ui/at-work-now";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { Figure } from "@lorebay/ui/figure";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@lorebay/ui/menu";
import type { Translate } from "@lorebay/ui/messages";
import { Spot } from "@lorebay/ui/spot";
import { Tile } from "@lorebay/ui/tile";
import { widgetTint } from "@lorebay/ui/widget-content";
import { ChevronRight, Ellipsis, X } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { catalog, type WidgetKind } from "./catalog";
import css from "./home-page-view.module.css";
import { SaveRefused, type HomeContributor, type HomeSpace } from "./model";

import { type Filter, type Option, type Preferences } from "./widget-options";

export function WidgetOptions({
  title,
  prefs,
  onPrefs,
  orders = [],
  filters = [],
  spaces,
  selectedSpaceIds,
  onScopeChange,
  phone = false,
}: {
  title: string;
  prefs: Preferences;
  onPrefs: (prefs: Preferences) => void;
  orders?: readonly Option[];
  filters?: readonly Filter[];
  spaces?: readonly HomeSpace[];
  selectedSpaceIds?: readonly string[];
  onScopeChange?: (spaceIds: readonly string[]) => void;
  phone?: boolean;
}) {
  const t = useTranslations();
  const hasSpaces = Boolean(spaces?.length && onScopeChange);
  if (!orders.length && !filters.length && !hasSpaces) return null;
  const scopeValue = !selectedSpaceIds?.length
    ? ""
    : selectedSpaceIds.length === 1
      ? selectedSpaceIds[0]
      : "__multiple__";
  return (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger
        render={
          <IconButton
            className={css.touchIcon}
            label={t("web.home.widgets.optionsLabel", { title })}
            icon={Ellipsis}
          />
        }
      />
      <MenuContent variant="view">
        {orders.length > 0 && (
          <MenuGroup>
            <MenuGroupLabel>{t("web.home.widgets.order")}</MenuGroupLabel>
            <MenuRadioGroup
              value={prefs.order}
              onValueChange={(order) => {
                onPrefs({ ...prefs, order });
              }}
            >
              {orders.map(({ value, label }) => (
                <MenuRadioItem key={value} value={value}>
                  {label}
                  <MenuItemIndicator keepMounted />
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuGroup>
        )}
        {filters.map(({ key, label, options }) => (
          <MenuGroup key={key}>
            <MenuSeparator />
            <MenuGroupLabel>{label}</MenuGroupLabel>
            <MenuRadioGroup
              value={prefs.filters[key] ?? ""}
              onValueChange={(filter) => {
                onPrefs({
                  ...prefs,
                  filters: { ...prefs.filters, [key]: filter },
                });
              }}
            >
              <MenuRadioItem value="">
                {t("web.home.widgets.all")}
                <MenuItemIndicator keepMounted />
              </MenuRadioItem>
              {options.map(({ value, label }) => (
                <MenuRadioItem key={value} value={value}>
                  {label}
                  <MenuItemIndicator keepMounted />
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuGroup>
        ))}
        {hasSpaces && spaces && onScopeChange && (
          <MenuGroup>
            {(orders.length > 0 || filters.length > 0) && <MenuSeparator />}
            <MenuGroupLabel>{t("web.home.widgets.spaces")}</MenuGroupLabel>
            <MenuRadioGroup
              value={scopeValue}
              onValueChange={(nextSpace) => {
                onScopeChange(
                  nextSpace && nextSpace !== "__multiple__" ? [nextSpace] : [],
                );
              }}
            >
              <MenuRadioItem value="">
                {t("web.home.widgets.allSpaces")}
                <MenuItemIndicator keepMounted />
              </MenuRadioItem>
              {spaces.map((space) => (
                <MenuRadioItem key={space.id} value={space.id}>
                  {space.name}
                  <MenuItemIndicator keepMounted />
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuGroup>
        )}
      </MenuContent>
    </Menu>
  );
}

export function WidgetCard({
  kind,
  spaces,
  title: suppliedTitle,
  headingNote,
  children,
  onOpen,
  href,
  onNavigate,
  scopes,
  onClear,
  onRetry,
  onHide,
  phone,
  loading = false,
  preview = false,
  waiting = false,
  hideHeader = false,
}: {
  kind: WidgetKind;
  spaces: readonly HomeSpace[];
  title?: string;
  headingNote?: ReactNode;
  children: ReactNode;
  onOpen?: () => void;
  href?: string;
  onNavigate?: (href: string) => void;
  scopes?: readonly string[];
  onClear?: (scope: string) => void;
  /** The widget couldn't load; this replaces its children with the failure. */
  onRetry?: () => void;
  onHide?: () => void;
  phone?: boolean;
  loading?: boolean;
  waiting?: boolean;
  preview?: boolean;
  hideHeader?: boolean;
}) {
  const t = useTranslations();
  const title = suppliedTitle ?? catalog(t)[kind].title;
  const titled = useRef<HTMLHeadingElement>(null);
  const [failure, setFailure] = useState<"none" | "current" | "recovered">(
    "none",
  );
  if (onRetry && failure !== "current") setFailure("current");
  if (!onRetry && !loading && failure === "current") setFailure("recovered");
  const showFailure = Boolean(onRetry) || (loading && failure === "current");
  const showAction =
    !preview && !loading && !showFailure && Boolean(href || onOpen);
  const heading = (
    <h2
      ref={titled}
      tabIndex={-1}
      className={css.widgetTitle}
      data-has-note={headingNote ? "" : undefined}
      aria-label={kind === "pinned" && onOpen && !preview ? title : undefined}
    >
      {href && !preview && !loading && !showFailure ? (
        <a
          className={css.widgetTitleAction}
          href={href}
          onClick={(event) => {
            followRouteLink(event, href, onNavigate);
          }}
        >
          <span>{title}</span>
          {!headingNote && (
            <Icon icon={ChevronRight} className={css.headArrow} />
          )}
        </a>
      ) : onOpen && !preview && !loading && !showFailure ? (
        <button
          className={css.widgetTitleAction}
          type="button"
          aria-label={
            kind === "pinned"
              ? t("web.home.widgets.seeAllPins", { title })
              : undefined
          }
          onClick={onOpen}
        >
          <span>{title}</span>
          {!headingNote && (
            <Icon icon={ChevronRight} className={css.headArrow} />
          )}
        </button>
      ) : (
        <span>{title}</span>
      )}
    </h2>
  );
  // A space the reader left has no name here, so it gets no chip.
  const knownScopes =
    scopes?.filter((scope) => spaces.some(({ id }) => id === scope)) ?? [];
  const menu = onHide ? (
    <Menu presentation={phone ? "sheet" : undefined}>
      <MenuTrigger
        render={
          <IconButton
            className={css.touchIcon}
            icon={Ellipsis}
            label={t("web.home.widgets.optionsLabel", { title })}
          />
        }
      />
      <MenuContent align="end">
        <MenuItem onSelect={onHide}>{t("web.home.widgets.hideSetup")}</MenuItem>
      </MenuContent>
    </Menu>
  ) : null;
  const content = (
    <>
      {knownScopes.length > 0 && (
        <div className={css.scopes}>
          {knownScopes.map((scope) => (
            <Button
              type="button"
              size="sm"
              variant="secondary"
              key={scope}
              trailingIcon={X}
              disabled={!onClear}
              aria-label={t("web.home.widgets.clearFilter", {
                space: `\u2068${spaces.find(({ id }) => id === scope)?.name ?? scope}\u2069`,
              })}
              onClick={({ currentTarget: chip }) => {
                const next =
                  chip.nextElementSibling ?? chip.previousElementSibling;
                (next instanceof HTMLElement ? next : titled.current)?.focus();
                onClear?.(scope);
              }}
            >
              {spaces.find(({ id }) => id === scope)?.name ?? scope}
            </Button>
          ))}
        </div>
      )}
      <div className={css.widgetBody}>
        {failure !== "none" ? (
          // Figure needs the same mount to restore focus and announce retry success.
          <Figure
            render={<div />}
            role="group"
            name={title}
            title={title}
            state={
              showFailure
                ? {
                    kind: "failed",
                    retrying: loading,
                    onRetry: () => onRetry?.(),
                  }
                : { kind: "ready" }
            }
          >
            {showFailure ? undefined : children}
          </Figure>
        ) : (
          children
        )}
      </div>
    </>
  );
  return (
    <section
      className={css.homeCard}
      data-kind={kind}
      data-waiting={waiting || undefined}
    >
      <Card className={waiting ? css.raisedWidget : css.traySheet}>
        {!hideHeader && (
          <header className={css.raisedHead}>
            {heading}
            {headingNote}
            {headingNote && showAction && href && (
              <a
                className={css.headArrowLink}
                href={href}
                aria-label={title}
                onClick={(event) => {
                  followRouteLink(event, href, onNavigate);
                }}
              >
                <Icon icon={ChevronRight} className={css.headArrow} />
              </a>
            )}
            {menu}
          </header>
        )}
        {content}
      </Card>
    </section>
  );
}

function AgentFace({
  request,
  actor,
  compact,
  asks,
}: {
  request: Request;
  actor?: HomeContributor;
  compact?: boolean;
  asks?: boolean;
}) {
  const t = useTranslations();
  const bareName = request.who ?? request.asker;
  const name = request.who ?? request.askerLabel ?? request.asker;
  const harness = request.who ? undefined : request.askerHarness;
  const speaker = (
    <>
      <bdi>{name}</bdi>
      {harness && (
        <>
          {" "}
          <HarnessLogo
            harness={harness}
            namedBy={bareName}
            presentation="nested"
          />
        </>
      )}
    </>
  );
  return (
    <span className={css.agent} data-compact={compact || undefined}>
      <Tile
        size={compact ? "xs" : "sm"}
        tone={widgetTint[actor?.tint ?? 1]}
        letter={personInitials(bareName, 1)}
      />
      <span>
        {asks
          ? t.rich("web.home.widgets.asks", { actor: () => speaker })
          : speaker}
      </span>
    </span>
  );
}

export function requestKindText(t: Translate, kind: Request["kind"]): string {
  switch (kind) {
    case "Question":
      return t("web.home.widgets.kindQuestion");
    case "Approval":
      return t("web.home.widgets.kindApproval");
    case "Review":
      return t("web.home.widgets.kindReview");
    case "Goal decision":
      return t("web.home.widgets.kindGoalDecision");
  }
}

export function RequestLine({
  request,
  actor,
  onOpen,
  lead = false,
}: {
  request: Request;
  actor?: HomeContributor;
  onOpen?: () => void;
  lead?: boolean;
}) {
  const t = useTranslations();
  const words = (
    <>
      <span className={css.requestWords}>
        <span className={css.requestByline}>
          {lead ? (
            <AgentFace
              request={request}
              actor={actor}
              compact
              asks={request.kind === "Question"}
            />
          ) : null}
          {!lead && <span>{requestKindText(t, request.kind)}</span>}
        </span>
        <strong>{request.question}</strong>
        {request.hold && (
          <span className={css.requestByline}>
            {t("web.home.widgets.answered", {
              answer: `\u2068${request.hold.optionLabel}\u2069`,
            })}
          </span>
        )}
        {request.amount && (
          <span className={css.requestByline}>{request.amount}</span>
        )}
      </span>
      <time className={css.age}>{request.age}</time>
    </>
  );
  return onOpen ? (
    <button
      className={css.requestLine}
      data-request-row={request.id}
      onClick={onOpen}
    >
      {words}
    </button>
  ) : (
    <div className={css.requestLine} data-request-row={request.id}>
      {words}
    </div>
  );
}

function DecisionAsker({
  request,
  actor,
  spaceName,
}: {
  request: Request;
  actor?: HomeContributor;
  spaceName?: string;
}) {
  const t = useTranslations();
  const bareName = request.who ?? request.asker;
  const name = request.who ?? request.askerLabel ?? request.asker;
  const harness = request.who ? undefined : request.askerHarness;
  const subtitle = request.blocking
    ? spaceName
      ? t("web.home.widgets.spaceBlocking", { space: spaceName })
      : t("web.home.widgets.blocking")
    : spaceName;
  return (
    <div className={css.decisionAsker}>
      <SharedAgentFace
        agent={{
          name: bareName,
          harness,
          tone: widgetTint[actor?.tint ?? 1],
        }}
        size="home"
      />
      <div className={css.decisionByline}>
        <strong>
          {request.kind === "Question" ? (
            t.rich("web.home.widgets.asks", {
              actor: () => <bdi>{name}</bdi>,
            })
          ) : (
            <bdi>{name}</bdi>
          )}
        </strong>
        {subtitle && <span>{subtitle}</span>}
      </div>
    </div>
  );
}

export function WaitingContents({
  requests,
  actor,
  first,
  refreshing,
  decisionNotes,
  onAnswer,
  requestInboxHref,
  inboxHref,
  onNavigate,
  phone,
  hideTotal,
  hideMore,
  headingLevel = 3,
  total,
  spaceName,
  preview,
  readOnly = false,
  quiet = false,
}: {
  requests: readonly Request[];
  actor?: HomeContributor;
  first?: Request;
  refreshing?: ReadonlySet<string>;
  decisionNotes?: Readonly<Record<string, WriteOutcome | undefined>>;
  onAnswer?: (
    request: Request,
    label: string,
    held: boolean,
    optionId?: string,
  ) => unknown;
  requestInboxHref?: string;
  inboxHref?: string;
  onNavigate?: (href: string) => void;
  phone: boolean;
  hideTotal?: boolean;
  hideMore?: boolean;
  headingLevel?: 2 | 3;
  total?: number;
  spaceName?: string;
  preview?: boolean;
  readOnly?: boolean;
  quiet?: boolean;
}) {
  const t = useTranslations();
  const format = useFormats();
  const [sendingId, setSendingId] = useState<string>();
  const [error, setError] = useState<{ id: string; text: string }>();
  if (!requests.length)
    return (
      <div className={css.asleep}>
        <Spot name="empty" />
        <span>{t("web.home.widgets.nothingWaiting")}</span>
      </div>
    );
  const shownTotal =
    total !== undefined ? Math.max(total, requests.length) : requests.length;
  const more = shownTotal - 1;
  const canPick = Boolean(
    first &&
    !readOnly &&
    !first.hold &&
    first.options?.length &&
    first.answerVersion !== undefined &&
    !needsStepUp(first) &&
    onAnswer,
  );
  const options = first?.options
    ? [
        ...first.options.filter((option) => option.recommended),
        ...first.options.filter((option) => !option.recommended),
      ]
    : [];
  const primaryOption = options[0];
  const busy = Boolean(
    first && (sendingId === first.id || refreshing?.has(first.id)),
  );
  const showError = first && error?.id === first.id ? error.text : undefined;
  const pickOption = (option: NonNullable<Request["options"]>[number]) => {
    if (!first || !onAnswer || busy) return;
    const targetId = first.id;
    setSendingId(targetId);
    setError(undefined);
    void Promise.resolve()
      .then(() => onAnswer(first, option.label, true, option.id))
      .catch((reason: unknown) => {
        setError({
          id: targetId,
          text:
            reason instanceof SaveRefused
              ? reason.message
              : t("web.home.view.saveError"),
        });
      })
      .finally(() => {
        setSendingId((current) => (current === targetId ? undefined : current));
      });
  };
  const openLabel = first?.options
    ? first.answerVersion !== undefined && !needsStepUp(first)
      ? t("web.home.widgets.answer")
      : t("web.home.widgets.open")
    : t("web.home.widgets.review");
  return (
    <div className={css.waitBody} data-phone={phone || undefined}>
      {!hideTotal && (
        <p
          className={css.waitNumber}
          aria-label={t("web.home.widgets.waitingCountLabel", {
            number: shownTotal,
            count: format.number(shownTotal),
          })}
        >
          <strong>{format.number(shownTotal)}</strong>
          <span>
            {t("web.home.widgets.waitingRequests", { count: shownTotal })}
          </span>
        </p>
      )}
      {first && !preview && (
        <div
          className={css.activeDecision}
          key={first.id}
          data-active-request={first.id}
        >
          <div className={css.decisionQuestion}>
            <DecisionAsker
              request={first}
              actor={actor}
              spaceName={spaceName}
            />
            {headingLevel === 2 ? (
              <h2 tabIndex={-1} data-home-question dir="auto">
                {first.question}
              </h2>
            ) : (
              <h3 tabIndex={-1} data-home-question dir="auto">
                {first.question}
              </h3>
            )}
            {first.movedReason && (
              <p className={css.heldDetail} dir="auto">
                {first.movedReason}
              </p>
            )}
          </div>
          {first.hold ? (
            <div className={css.heldAnswer} role="status">
              <p>
                {t("web.home.widgets.answered", {
                  answer: `\u2068${first.hold.optionLabel}\u2069`,
                })}
              </p>
              {requestInboxHref && (
                <Link
                  href={requestInboxHref}
                  onClick={(event) => {
                    followRouteLink(event, requestInboxHref, onNavigate);
                  }}
                >
                  {t("web.home.widgets.undoInInbox")}
                </Link>
              )}
            </div>
          ) : canPick && primaryOption ? (
            <div className={css.decisionAnswers}>
              {phone &&
                primaryOption.recommended &&
                (() => {
                  const bareName = first.who ?? first.asker;
                  const recommender =
                    first.who ?? first.askerLabel ?? first.asker;
                  const recommenderHarness = first.who
                    ? undefined
                    : first.askerHarness;
                  return (
                    <p className={css.recommendsHint}>
                      <span className={css.recommendsFace} aria-hidden="true">
                        <Tile
                          className={css.recommendsTile}
                          size="sm"
                          letter={personInitials(bareName, 1)}
                          tone={widgetTint[actor?.tint ?? 1]}
                        />
                        {recommenderHarness && (
                          <span className={css.recommendsBadge}>
                            <HarnessLogo
                              harness={recommenderHarness}
                              namedBy={bareName}
                              presentation="nested"
                            />
                          </span>
                        )}
                      </span>
                      <span>
                        {t("web.home.widgets.recommends", {
                          name: recommender,
                        })}
                      </span>
                    </p>
                  );
                })()}
              <Button
                type="button"
                variant={quiet ? "secondary" : "primary"}
                size={phone ? "touch" : "md"}
                className={
                  !phone && primaryOption.recommended
                    ? css.primaryRecommendButton
                    : undefined
                }
                disabled={busy}
                onClick={() => {
                  pickOption(primaryOption);
                }}
              >
                {!phone && primaryOption.recommended
                  ? (() => {
                      const bareName = first.who ?? first.asker;
                      const recommender =
                        first.who ?? first.askerLabel ?? first.asker;
                      const recommenderHarness = first.who
                        ? undefined
                        : first.askerHarness;
                      return (
                        <span className={css.primaryRecommendRow}>
                          <span>{primaryOption.label}</span>
                          <span className={css.recommendsChip}>
                            <span
                              className={css.recommendsFace}
                              aria-hidden="true"
                            >
                              <Tile
                                className={css.recommendsTile}
                                size="sm"
                                letter={personInitials(bareName, 1)}
                                tone={widgetTint[actor?.tint ?? 1]}
                              />
                              {recommenderHarness && (
                                <span className={css.recommendsBadge}>
                                  <HarnessLogo
                                    harness={recommenderHarness}
                                    namedBy={bareName}
                                    presentation="nested"
                                  />
                                </span>
                              )}
                            </span>
                            <span>
                              {t("web.home.widgets.recommends", {
                                name: recommender,
                              })}
                            </span>
                          </span>
                        </span>
                      );
                    })()
                  : primaryOption.label}
              </Button>
              {requestInboxHref &&
                (phone ? (
                  <Button
                    variant="secondary"
                    size="touch"
                    render={<a href={requestInboxHref} />}
                    onClick={(event) => {
                      followRouteLink(event, requestInboxHref, onNavigate);
                    }}
                  >
                    {t("web.home.widgets.moreAnswers")}
                  </Button>
                ) : (
                  <a
                    className={css.moreAnswersLink}
                    href={requestInboxHref}
                    onClick={(event) => {
                      followRouteLink(event, requestInboxHref, onNavigate);
                    }}
                  >
                    <span>{t("web.home.widgets.moreAnswers")}</span>
                    <Icon icon={ChevronRight} />
                  </a>
                ))}
              <WriteLine outcome={decisionNotes?.[first.id]} />
              {showError && <p role="alert">{showError}</p>}
            </div>
          ) : (
            !readOnly && (
              <div className={css.decisionAnswers}>
                {first.heldSpaceDetail && (
                  <p className={css.heldDetail}>{first.heldSpaceDetail}</p>
                )}
                {requestInboxHref && (
                  <Button
                    size={phone ? "touch" : "md"}
                    variant={quiet ? "secondary" : "primary"}
                    render={<a href={requestInboxHref} />}
                    onClick={(event) => {
                      followRouteLink(event, requestInboxHref, onNavigate);
                    }}
                  >
                    {openLabel}
                  </Button>
                )}
              </div>
            )
          )}
        </div>
      )}
      {more > 0 && !hideMore && !preview && inboxHref && (
        <footer className={css.waitFoot}>
          <a
            href={inboxHref}
            onClick={(event) => {
              followRouteLink(event, inboxHref, onNavigate);
            }}
            aria-label={t("web.home.widgets.moreInInboxLabel", {
              number: more,
              count: format.number(more),
            })}
          >
            <span dir="auto">
              {t("web.home.widgets.more", {
                number: more,
                count: format.number(more),
              })}
            </span>
            <Icon icon={ChevronRight} />
          </a>
        </footer>
      )}
    </div>
  );
}
