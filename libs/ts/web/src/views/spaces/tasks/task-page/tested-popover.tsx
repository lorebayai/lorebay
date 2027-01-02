import { personFirstName } from "@lorebay/ui/person-initials";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import {
  Popover,
  PopoverContent,
  PopoverTitle,
  PopoverTrigger,
} from "@lorebay/ui/popover";
import { Textarea } from "@lorebay/ui/textarea";
import { UnsentWords } from "@lorebay/ui/unsent-words";
import { Check, ChevronRight, FileText, X } from "lucide-react";
import {
  Fragment,
  useContext,
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import {
  allowedRouteHref,
  allowedSourceHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import type { FileRecord } from "./files-model";
import { Disc, Name, Pips, TaskLink, TaskNavigation, Who } from "./frame";
import {
  isUnrequestedDelivery,
  type Tested,
  type TestedOutcome,
} from "./model";
import { showsTested } from "./review-bar";
import { Row, StaticRow, WhenAppeared } from "./tabs";
import { checkedWords, type TaskView } from "./use-task";
import tested from "./tested-popover.module.css";
import css from "./tabs.module.css";

const LINK_MAX_BYTES = 2048;

export function isUsableLink(
  raw: string | undefined,
  scope: SceneNavigation | undefined,
): raw is string {
  if (!raw || /[\s\p{Cc}]/u.test(raw) || raw !== raw.trim()) return false;
  if (new TextEncoder().encode(raw).byteLength > LINK_MAX_BYTES) return false;
  if (!safeEvidenceHref(raw, scope)) return false;
  const parsed = URL.parse(raw);
  return Boolean(
    parsed &&
    (parsed.protocol === "http:" || parsed.protocol === "https:") &&
    parsed.host &&
    !parsed.username &&
    !parsed.password,
  );
}

type CheckSubmissionOutcome = {
  ok: boolean;
  error?: string;
  latest?: boolean;
};

function EvidencePreview({
  text,
  children,
}: {
  text: string;
  children: ReactNode;
}) {
  const t = useTranslations();
  const [open, setOpen] = useState(false);
  return (
    <Disclosure open={open} onOpenChange={setOpen}>
      {!open && (
        <p className={css.evidencePreview} dir="auto">
          {text}
        </p>
      )}
      <DisclosureTrigger variant="inline">
        {t(open ? "web.tasks.taskPage.showLess" : "web.tasks.taskPage.showAll")}
      </DisclosureTrigger>
      <DisclosurePanel>
        <div className={css.evidenceDetails}>{children}</div>
      </DisclosurePanel>
    </Disclosure>
  );
}

function CheckThis({
  item,
  view,
  preview,
  children,
}: {
  item: Tested;
  view: TaskView;
  preview?: string;
  children: ReactNode;
}) {
  const t = useTranslations();
  const scope = useContext(TaskNavigation);
  const blocked = !view.canCheck;
  const blockedId = useId();
  const usableLink = isUsableLink(item.evidence, scope)
    ? item.evidence
    : undefined;
  const draftKey = `${String(view.version)}:${item.id}`;
  const saved = view.checkDrafts[draftKey];
  const words = saved?.words ?? "";
  const [open, setOpen] = useState(
    view.initialCheck === item.id || Boolean(words.trim()),
  );
  const [outcome, setOutcome] = useState<"passed" | "failed" | undefined>(
    saved?.outcome,
  );
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<{ message: string; latest?: boolean }>();
  const pendingRef = useRef(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const pass = useRef<HTMLButtonElement>(null);
  const fail = useRef<HTMLButtonElement>(null);
  const evidence = useRef<HTMLTextAreaElement>(null);
  const errorBox = useRef<HTMLDivElement>(null);
  const editor = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!outcome) return;
    if (view.phone) editor.current?.scrollIntoView({ block: "nearest" });
    evidence.current?.focus({ preventScroll: view.phone });
  }, [outcome, view.phone]);

  useEffect(() => {
    if (!error) return;
    requestAnimationFrame(() =>
      errorBox.current?.focus({ preventScroll: true }),
    );
  }, [error]);

  function cancel() {
    if (pendingRef.current) return;
    setError(undefined);
    if (outcome) {
      setOutcome(undefined);
      view.discardCheckDraft(draftKey);
      const choice = outcome === "failed" ? fail : pass;
      requestAnimationFrame(() =>
        choice.current?.focus({ preventScroll: true }),
      );
    } else {
      setOpen(false);
      requestAnimationFrame(() =>
        trigger.current?.focus({ preventScroll: true }),
      );
    }
  }

  async function save(
    result: "passed" | "failed",
    submission: string,
    source: HTMLElement | null,
  ) {
    if (pendingRef.current || blocked) return;
    pendingRef.current = true;
    setPending(true);
    setError(undefined);
    const row = source?.closest("li");
    const submittedWords = words;
    try {
      const answer = (await (view.record(
        item.id,
        result,
        submission,
      ) as unknown)) as CheckSubmissionOutcome | undefined;
      if (answer && !answer.ok) {
        setError({
          message: answer.error ?? t("web.tasks.taskReview.saveCheckRetry"),
          latest: answer.latest,
        });
        return;
      }
      setOutcome(undefined);
      setOpen(false);
      view.discardCheckDraft(draftKey, {
        outcome: result,
        words: submittedWords,
      });
      requestAnimationFrame(() =>
        row?.querySelector<HTMLButtonElement>("button")?.focus({
          preventScroll: true,
        }),
      );
    } finally {
      pendingRef.current = false;
      setPending(false);
    }
  }

  if (!open)
    return (
      <>
        {children}
        {!blocked && (
          <Button
            ref={trigger}
            size={view.buttonSize}
            className={css.check}
            data-phone={view.phone || undefined}
            onClick={() => {
              setOpen(true);
              requestAnimationFrame(() =>
                pass.current?.focus({ preventScroll: true }),
              );
            }}
          >
            {t("web.tasks.taskReview.checkThis")}
          </Button>
        )}
      </>
    );

  const trimmed = words.trim();
  if (blocked && !trimmed) return children;
  const canSubmit =
    !blocked &&
    Boolean(outcome) &&
    (Boolean(trimmed) ||
      (outcome === "failed" && Boolean(usableLink)) ||
      (outcome === "passed" && Boolean(usableLink)));

  const recordButton = (
    <Button
      key="record"
      type="submit"
      size={view.buttonSize}
      loading={pending}
      disabled={!canSubmit}
      aria-describedby={blocked ? blockedId : undefined}
    >
      {t(
        outcome === "failed"
          ? "web.tasks.taskReview.recordFailure"
          : "web.tasks.taskReview.recordPass",
      )}
    </Button>
  );
  const cancelButton = (
    <Button
      key="cancel"
      type="button"
      size={view.buttonSize}
      variant="secondary"
      disabled={pending}
      onClick={cancel}
    >
      {t("web.tasks.taskPage.cancelAction")}
    </Button>
  );
  const phoneEditor = view.phone && Boolean(outcome);
  const form = (
    <form
      noValidate
      className={css.form}
      data-check-verdict={outcome ? "" : undefined}
      onSubmit={(event) => {
        event.preventDefault();
        if (blocked || !outcome || !canSubmit) return;
        const payload =
          trimmed || (outcome === "failed" && usableLink ? usableLink : "");
        void save(outcome, payload, event.currentTarget);
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
        event.preventDefault();
        event.stopPropagation();
        cancel();
      }}
    >
      {error && (
        <div
          ref={errorBox}
          tabIndex={-1}
          className={css.checkError}
          data-check-error=""
        >
          <OutcomeLine
            outcome={{ kind: "refused", message: error.message }}
            action={
              error.latest
                ? {
                    label: t("web.tasks.taskReview.viewLatestVersion"),
                    onClick: () => {
                      setError(undefined);
                      setOpen(false);
                      view.latest();
                    },
                  }
                : undefined
            }
          />
        </div>
      )}
      {outcome ? (
        <>
          <label className={css.checkEvidence}>
            {t(
              outcome === "failed"
                ? "web.tasks.taskReview.whatDidYouSee"
                : "web.tasks.taskReview.whatPassed",
            )}
            <Textarea
              ref={evidence}
              placeholder={t("web.tasks.taskReview.whatYouSawPlaceholder")}
              rows={2}
              aria-required={!usableLink}
              readOnly={pending || blocked}
              value={words}
              onChange={(event) => {
                view.setCheckDraft(item, outcome, event.target.value);
              }}
            />
          </label>
          {blocked && (
            <p id={blockedId} className={css.outcomeMeta} role="status">
              {t("web.tasks.taskReview.readOnly")}
            </p>
          )}
          <div className={css.pair} data-phone={view.phone || undefined}>
            {view.phone
              ? [recordButton, cancelButton]
              : [cancelButton, recordButton]}
          </div>
        </>
      ) : (
        <>
          <div
            className={css.pair}
            data-check-choice=""
            data-phone={view.phone || undefined}
          >
            <Button
              ref={pass}
              type="button"
              size={view.buttonSize}
              leadingIcon={Check}
              loading={pending}
              onClick={(event) => {
                if (usableLink) void save("passed", "", event.currentTarget);
                else {
                  setOutcome("passed");
                  view.setCheckDraft(item, "passed", words);
                }
              }}
            >
              {t("web.tasks.taskReview.passAction")}
            </Button>
            <Button
              ref={fail}
              type="button"
              size={view.buttonSize}
              leadingIcon={X}
              disabled={pending}
              onClick={() => {
                setOutcome("failed");
                view.setCheckDraft(item, "failed", words);
              }}
            >
              {t("web.tasks.taskReview.failAction")}
            </Button>
          </div>
          <Button
            type="button"
            size={view.buttonSize}
            variant="ghost"
            className={css.cancel}
            data-phone={view.phone || undefined}
            disabled={pending}
            onClick={cancel}
          >
            {t("web.tasks.taskPage.cancelAction")}
          </Button>
        </>
      )}
    </form>
  );
  return phoneEditor ? (
    <div ref={editor} className={css.checkEditor} data-check-editor="">
      {preview ? (
        <EvidencePreview text={preview}>{children}</EvidencePreview>
      ) : (
        children
      )}
      {form}
    </div>
  ) : (
    <>
      {children}
      {form}
    </>
  );
}

function testedMeta(t: Translate, item: Tested): ReactNode {
  if (!item.who) return item.stateLine ?? t("web.tasks.taskReview.notRun");
  const first = item.whoKind === "agent" ? item.who : personFirstName(item.who);
  const fallback = t("web.tasks.taskReview.testedMetaFallback", {
    state: item.state,
    first,
  });
  const words = item.stateLine ?? fallback;
  return (
    <span title={item.when}>
      <Who name={item.who} words={words} />
    </span>
  );
}

function outcomeVerdictLabel(t: Translate, outcome: TestedOutcome): string {
  if (!outcome.pass) return t("web.tasks.taskReview.outcomeFailed");
  return t(
    outcome.independent
      ? "web.tasks.taskReview.outcomePassed"
      : "web.tasks.taskReview.outcomeClaimedPass",
  );
}

export function safeEvidenceHref(
  raw: string,
  scope: SceneNavigation | undefined,
): { href: string; external: boolean } | undefined {
  if (/[\s\p{Cc}]/u.test(raw)) return undefined;
  if (scope) {
    const base = scope.webBase ?? "";
    const internal = allowedRouteHref(base, scope.navigation, raw, undefined, {
      spaceId: scope.spaceId,
    });
    if (internal) return { href: internal, external: false };
    const external = allowedSourceHref(base, scope.navigation, raw, undefined, {
      spaceId: scope.spaceId,
    });
    return external ? { href: external, external: true } : undefined;
  }
  const parsed = URL.parse(raw);
  if (
    parsed &&
    raw === raw.trim() &&
    (parsed.protocol === "http:" || parsed.protocol === "https:") &&
    !parsed.username &&
    !parsed.password
  ) {
    return { href: parsed.href, external: true };
  }
  return undefined;
}

const URL_IN_TEXT = /(https?:\/\/[^\s<>"'`]+)/gu;
const TRAILING_PUNCTUATION = /[.,;:!?)\]}]+$/u;

export function renderLinkedText(
  text: string,
  scope: SceneNavigation | undefined,
): ReactNode {
  const parts: ReactNode[] = [];
  let last = 0;
  for (const match of text.matchAll(URL_IN_TEXT)) {
    const index = match.index;
    let rawUrl = match[0];
    const trailing = rawUrl.match(TRAILING_PUNCTUATION)?.[0] ?? "";
    if (trailing) rawUrl = rawUrl.slice(0, -trailing.length);
    const resolved = rawUrl ? safeEvidenceHref(rawUrl, scope) : undefined;
    if (!resolved) continue;
    if (index > last) parts.push(text.slice(last, index));
    parts.push(
      resolved.external ? (
        <Link
          key={index}
          variant="prose"
          href={resolved.href}
          target="_blank"
          rel="noopener noreferrer"
        >
          {rawUrl}
        </Link>
      ) : (
        <TaskLink key={index} variant="prose" href={resolved.href}>
          {rawUrl}
        </TaskLink>
      ),
    );
    if (trailing) parts.push(trailing);
    last = index + rawUrl.length + trailing.length;
  }
  if (parts.length === 0) return text;
  if (last < text.length) parts.push(text.slice(last));
  return <Fragment>{parts}</Fragment>;
}

function EvidenceText({ evidence }: { evidence: string }) {
  const scope = useContext(TaskNavigation);
  const direct = safeEvidenceHref(evidence, scope);
  if (direct) {
    return direct.external ? (
      <Link
        variant="prose"
        className={css.evidenceLink}
        href={direct.href}
        target="_blank"
        rel="noopener noreferrer"
      >
        {evidence}
      </Link>
    ) : (
      <TaskLink variant="prose" className={css.evidenceLink} href={direct.href}>
        {evidence}
      </TaskLink>
    );
  }
  return (
    <span className={css.evidenceText} dir="auto">
      {renderLinkedText(evidence, scope)}
    </span>
  );
}

function OutcomeEntry({
  outcome,
  scope,
}: {
  outcome: TestedOutcome;
  scope: SceneNavigation | undefined;
}) {
  const t = useTranslations();
  return (
    <li className={css.outcomeRow}>
      <Who
        name={outcome.by.name}
        words={
          <>
            <Name name={outcome.by.name} harness={outcome.by.harness} />
            <span className={css.outcomeMeta}>
              {" "}
              · {outcomeVerdictLabel(t, outcome)}
              {outcome.at && ` · ${outcome.at}`}
            </span>
          </>
        }
      />
      {outcome.note && (
        <p className={css.outcomeNote}>
          <q>{renderLinkedText(outcome.note, scope)}</q>
        </p>
      )}
      {outcome.evidence && <EvidenceText evidence={outcome.evidence} />}
    </li>
  );
}

function Evidence({
  item,
  view,
  latest,
  onOpenEvidence,
}: {
  item: Tested;
  view: TaskView;
  latest: boolean;
  onOpenEvidence?: (file: FileRecord) => void;
}) {
  const t = useTranslations();
  const scope = useContext(TaskNavigation);
  const { evidence, outcomes } = item;
  const file =
    view.files.find(
      ({ id }) => id === item.evidenceFileKey || id === evidence,
    ) ??
    (evidence && !item.evidenceFileKey
      ? view.files.find(({ filename }) => filename === evidence)
      : undefined);
  const evidenceNotice = file?.tombstone ?? item.evidenceTombstone;
  const showItemEvidence =
    Boolean(evidence) &&
    (!outcomes?.length ||
      outcomes.every((entry) => entry.evidence !== evidence));
  const hasClaim =
    item.claimedOutcome !== undefined && item.claimedOutcome !== "not_run";
  const claimActor =
    item.claimedBy ?? (!outcomes?.length ? item.who : undefined);
  const claimHarness = item.claimedBy ? item.claimHarness : item.harness;
  const showStandaloneClaim = hasClaim && Boolean(claimActor);
  const showLegacyMeta = !hasClaim && !outcomes?.length;
  const evidenceNode = file ? (
    <>
      <button
        type="button"
        className={css.evidence}
        onClick={() => {
          if (onOpenEvidence) onOpenEvidence(file);
          else view.openResultFile(file);
        }}
      >
        <Icon icon={FileText} /> {file.filename ?? file.title}
      </button>
      {evidenceNotice && <p className={css.evidenceText}>{evidenceNotice}</p>}
    </>
  ) : item.evidenceTombstone ? (
    <p className={css.evidenceText}>
      {item.evidenceFileKey ? `${item.evidenceFileKey} · ` : ""}
      {item.evidenceTombstone}
    </p>
  ) : (
    showItemEvidence && evidence && <EvidenceText evidence={evidence} />
  );

  const details = (
    <>
      {showLegacyMeta && item.words && (
        <p>
          <q>{renderLinkedText(item.words, scope)}</q>
        </p>
      )}
      {showLegacyMeta && item.who && (
        <p className={css.outcomeMeta}>
          <Who
            name={item.who}
            harness={item.harness}
            words={
              item.when ? (
                <>
                  <Name name={item.who} harness={item.harness} />
                  {` · ${item.when}`}
                </>
              ) : undefined
            }
          />
        </p>
      )}
      {!showStandaloneClaim && evidenceNode}
      {(showStandaloneClaim || (outcomes && outcomes.length > 0)) && (
        <ul className={css.outcomeList}>
          {showStandaloneClaim && claimActor && (
            <li className={css.outcomeRow}>
              <Who
                name={claimActor}
                words={
                  <>
                    <Name name={claimActor} harness={claimHarness} />
                    <span className={css.outcomeMeta}>
                      {" "}
                      ·{" "}
                      {t(
                        item.claimedOutcome === "fail"
                          ? "web.tasks.taskReview.outcomeFailed"
                          : "web.tasks.taskReview.outcomeClaimedPass",
                      )}
                    </span>
                  </>
                }
              />
              {evidenceNode}
            </li>
          )}
          {outcomes?.map((outcome) => (
            <OutcomeEntry key={outcome.id} outcome={outcome} scope={scope} />
          ))}
        </ul>
      )}
      <WhenAppeared view={view} id={item.id} />
    </>
  );
  if (!latest) return details;
  const outcomeWithEvidence = outcomes?.findLast(
    ({ note, evidence }) => note || evidence,
  );
  const preview =
    evidenceNotice ??
    item.outcomeEvidence ??
    item.words ??
    outcomeWithEvidence?.evidence ??
    outcomeWithEvidence?.note ??
    file?.filename ??
    file?.title ??
    evidence;
  return (
    <CheckThis
      key={`${view.taskId}:${String(view.version)}:${item.id}`}
      item={item}
      view={view}
      preview={preview}
    >
      {details}
    </CheckThis>
  );
}

export function CheckDraftList({
  drafts,
  phone,
  onDismiss,
}: {
  drafts: readonly {
    key: string;
    itemTitle: string;
    words: string;
  }[];
  phone: boolean;
  onDismiss: (key: string) => void;
}) {
  const t = useTranslations();
  return drafts.map(({ key, itemTitle, words }) => (
    <div key={key} data-check-draft="">
      <p className={css.outcomeMeta} role="status">
        {t("web.tasks.taskReview.readOnly")}
      </p>
      <UnsentWords
        title={itemTitle}
        words={words}
        phone={phone}
        onDismiss={() => {
          onDismiss(key);
        }}
      />
    </div>
  ));
}

export function ReadOnlyCheckDrafts({ view }: { view: TaskView }) {
  if (view.reviewOpen || !view.readOnlyCheckDrafts.length) return null;
  return (
    <CheckDraftList
      drafts={view.readOnlyCheckDrafts}
      phone={view.phone}
      onDismiss={(key) => {
        view.discardCheckDraft(key);
      }}
    />
  );
}

export function TestedRows({
  view,
  onOpenEvidence,
}: {
  view: TaskView;
  onOpenEvidence?: (file: FileRecord) => void;
}) {
  const t = useTranslations();
  const latest = view.version === view.latestVersion;
  const [open, setOpen] = useState<string | null>(() =>
    view.initialTestedRow
      ? `${view.taskId}:${String(view.version)}:${view.initialTestedRow}`
      : null,
  );
  const ordered = [...view.tested].sort(
    (a, b) => Number(b.state === "failed") - Number(a.state === "failed"),
  );
  return (
    <ul className={css.list}>
      {ordered.map((item) => {
        const rowKey = `${view.taskId}:${String(view.version)}:${item.id}`;
        return (
          <Row
            key={rowKey}
            disc={<Disc state={item.state} />}
            name={<q dir="auto">{item.title}</q>}
            meta={testedMeta(t, item)}
            open={open === rowKey}
            onOpen={() => {
              setOpen(open === rowKey ? null : rowKey);
            }}
          >
            <Evidence
              item={item}
              view={view}
              latest={latest}
              onOpenEvidence={onOpenEvidence}
            />
          </Row>
        );
      })}
    </ul>
  );
}

export function TestedContent({
  view,
  onOpenEvidence,
}: {
  view: TaskView;
  onOpenEvidence?: (file: FileRecord) => void;
}) {
  const t = useTranslations();
  const recovery =
    view.checkRecovery &&
    (!view.canCheck || view.version !== view.checkRecovery.version)
      ? view.checkRecovery
      : undefined;
  const recoveryLine = recovery && (
    <div className={css.checkError} data-check-recovery="">
      <OutcomeLine
        outcome={{ kind: "refused", message: recovery.message }}
        action={{
          label: t("web.tasks.taskReview.viewLatestVersion"),
          onClick: () => {
            view.latest();
          },
        }}
      />
    </div>
  );
  if (!view.tested.length) {
    return (
      <>
        {recoveryLine}
        <ul className={css.list}>
          <StaticRow
            name={t("web.tasks.taskReview.testedLabel")}
            meta={t("web.tasks.taskReview.noneStated")}
          />
        </ul>
      </>
    );
  }
  return (
    <>
      {recoveryLine}
      <TestedRows
        key={`${view.taskId}:${String(view.version)}`}
        view={view}
        onOpenEvidence={onOpenEvidence}
      />
    </>
  );
}

/** A finished task nobody checked says so in words, not as an empty figure. */
export function isUnchecked(view: TaskView) {
  return (
    (isUnrequestedDelivery(view.scene) || view.scene.status === "accepted") &&
    view.tested.length > 0 &&
    view.tested.every(
      ({ state }) => state === "claimed" || state === "unchecked",
    )
  );
}

/** The line's message when nothing is checked: an accepted result no longer asks for a check. */
export function uncheckedKey(view: TaskView) {
  return view.scene.status === "accepted"
    ? "web.tasks.seeTested"
    : "web.tasks.notChecked";
}

function checksWords(t: Translate, view: TaskView) {
  return view.tested.length
    ? (view.verifiedCount ?? checkedWords(view.tested, t))
    : t("web.tasks.taskReview.noneStated");
}

/** What Tested says in one line: the pips and how many items were checked. */
export function ChecksSummary({
  view,
  className,
}: {
  view: TaskView;
  className?: string;
}) {
  const t = useTranslations();
  const unchecked = isUnchecked(view);
  const words = unchecked ? t("web.tasks.notChecked") : checksWords(t, view);
  // Only the line that opens the list changes; the list still says nothing was checked.
  const line = unchecked ? t(uncheckedKey(view)) : words;
  const figure = view.tested.length > 0 && !unchecked;
  const [open, setOpen] = useState(
    Boolean(view.initialTested || view.initialCheck || view.initialTestedRow),
  );
  const historyToken = view.historyRequest?.token;
  const [seenHistoryToken, setSeenHistoryToken] = useState(historyToken);
  if (historyToken !== seenHistoryToken) {
    setSeenHistoryToken(historyToken);
    setOpen(false);
  }
  const openEvidence = (file: FileRecord) => {
    setOpen(false);
    view.openResultFile(file);
  };
  if (!showsTested(view)) return null;
  const summary = (
    <span className={tested.body}>
      {figure && <Pips items={view.tested} />}
      {!view.tested.length && (
        <span>{t("web.tasks.taskReview.testedLabel")}</span>
      )}
      <bdi>{line}</bdi>
      {unchecked && <Icon icon={ChevronRight} />}
    </span>
  );
  const title = (
    <span className={tested.title}>
      <span>{t("web.tasks.taskReview.testedLabel")}</span>
      <span className={tested.figure}>
        {figure && <Pips items={view.tested} />}
        {view.tested.length > 0 && <bdi>{words}</bdi>}
      </span>
    </span>
  );
  if (view.phone) {
    return (
      <>
        <Button
          variant="ghost"
          size="touch"
          className={[tested.summary, className].filter(Boolean).join(" ")}
          aria-label={
            view.tested.length > 0
              ? t("web.tasks.taskReview.testedSummaryAria", { line })
              : undefined
          }
          aria-haspopup="dialog"
          onClick={() => {
            setOpen(true);
          }}
        >
          {summary}
        </Button>
        <PhoneSheet open={open} onOpenChange={setOpen}>
          <PhoneSheetContent
            variant="question"
            size="tall"
            title={t("web.tasks.taskReview.testedLabel")}
            context={view.tested.length > 0 ? words : undefined}
            detail={
              <div className={tested.sheet}>
                <TestedContent view={view} onOpenEvidence={openEvidence} />
              </div>
            }
          >
            {view.canDecideResult && view.decisionAsk?.kind === "verdict" ? (
              <PhoneSheetAction
                variant="primary"
                data-review-from-tested=""
                onClick={() => {
                  view.openReview();
                }}
              >
                {t("web.tasks.taskReview.reviewVersion", {
                  version: view.version,
                })}
              </PhoneSheetAction>
            ) : null}
          </PhoneSheetContent>
        </PhoneSheet>
      </>
    );
  }
  return (
    <Popover open={open} onOpenChange={setOpen} presentation="popover">
      <PopoverTrigger
        render={
          <Button
            variant="ghost"
            className={[tested.summary, className].filter(Boolean).join(" ")}
            aria-label={
              view.tested.length > 0
                ? t("web.tasks.taskReview.testedSummaryAria", { line })
                : undefined
            }
          />
        }
      >
        {summary}
      </PopoverTrigger>
      <PopoverContent align="end" className={tested.popover}>
        <PopoverTitle className={tested.heading}>{title}</PopoverTitle>
        <div className={tested.rows}>
          <TestedContent view={view} onOpenEvidence={openEvidence} />
        </div>
      </PopoverContent>
    </Popover>
  );
}
