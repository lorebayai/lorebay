import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { Textarea } from "@lorebay/ui/textarea";
import { Check, FileText, X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { FileRecord } from "./files-model";
import { Disc, Named, Pips, Who } from "./frame";
import type { Tested } from "./model";
import { Row, WhenAppeared } from "./tabs";
import { checkedWords, type TaskView } from "./use-task";
import css from "./tabs.module.css";

function CheckThis({ item, view }: { item: Tested; view: TaskView }) {
  const [words, setWords] = useState("");
  const [open, setOpen] = useState(view.initialCheck === item.id);
  const [outcome, setOutcome] = useState<"passed" | "failed">();
  const trigger = useRef<HTMLButtonElement>(null);
  const pass = useRef<HTMLButtonElement>(null);
  const fail = useRef<HTMLButtonElement>(null);
  const evidence = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    if (outcome) evidence.current?.focus();
  }, [outcome]);

  function cancel() {
    if (outcome) {
      setOutcome(undefined);
      setWords("");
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

  function save(result: "passed" | "failed", source: HTMLElement) {
    const row = source.closest("li");
    view.record(item.id, result, words.trim());
    setWords("");
    setOutcome(undefined);
    setOpen(false);
    requestAnimationFrame(() =>
      row?.querySelector<HTMLButtonElement>("button")?.focus({
        preventScroll: true,
      }),
    );
  }

  if (!open)
    return (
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
        Check this
      </Button>
    );

  return (
    <form
      className={css.form}
      onSubmit={(event) => {
        event.preventDefault();
        if (outcome && (words.trim() || item.evidence))
          save(outcome, event.currentTarget);
      }}
      onKeyDown={(event) => {
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        cancel();
      }}
    >
      {outcome ? (
        <>
          <label className={css.checkEvidence}>
            {outcome === "failed" ? "What did you see?" : "What passed?"}
            <Textarea
              ref={evidence}
              placeholder="What you saw, or a link"
              rows={2}
              required={!item.evidence}
              value={words}
              onChange={(event) => {
                setWords(event.target.value);
              }}
            />
          </label>
          <div className={css.pair} data-phone={view.phone || undefined}>
            <Button
              type="submit"
              size={view.buttonSize}
              disabled={!words.trim() && !item.evidence}
            >
              {outcome === "failed" ? "Record failure" : "Record pass"}
            </Button>
            <Button
              type="button"
              size={view.buttonSize}
              variant="ghost"
              onClick={cancel}
            >
              Cancel
            </Button>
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
              onClick={(event) => {
                if (item.evidence) save("passed", event.currentTarget);
                else setOutcome("passed");
              }}
            >
              Pass
            </Button>
            <Button
              ref={fail}
              type="button"
              size={view.buttonSize}
              leadingIcon={X}
              onClick={() => {
                setOutcome("failed");
              }}
            >
              Fail
            </Button>
          </div>
          <Button
            type="button"
            size={view.buttonSize}
            variant="ghost"
            onClick={cancel}
          >
            Cancel
          </Button>
        </>
      )}
    </form>
  );
}

function testedMeta(item: Tested): ReactNode {
  if (!item.who) return "not run";
  const first = item.who.split(" ")[0] ?? item.who;
  const words =
    item.state === "failed"
      ? `failure reported by ${first}`
      : item.state === "passed"
        ? `${first} checked this`
        : `${first} says it passes`;
  return (
    <span title={item.when}>
      <Who name={item.who} words={<Named>{words}</Named>} />
    </span>
  );
}

function Evidence({
  item,
  view,
  onOpenEvidence,
}: {
  item: Tested;
  view: TaskView;
  onOpenEvidence?: (file: FileRecord) => void;
}) {
  const { evidence } = item;
  const file = evidence
    ? view.files.find(
        ({ id, filename }) => id === evidence || filename === evidence,
      )
    : undefined;
  return (
    <>
      {item.words && (
        <p>
          <q>{item.words}</q>
        </p>
      )}
      {file ? (
        <>
          <button
            type="button"
            className={css.evidence}
            onClick={() => {
              if (onOpenEvidence) onOpenEvidence(file);
              else view.openFilePreview(file.id);
            }}
          >
            <Icon icon={FileText} /> {evidence}
          </button>
          {file.tombstone && <p>{file.tombstone}</p>}
        </>
      ) : (
        evidence && <span>{evidence}</span>
      )}
      <WhenAppeared view={view} id={item.id} />
      {view.canCheck && <CheckThis item={item} view={view} />}
    </>
  );
}

export function TestedRows({
  view,
  onOpenEvidence,
}: {
  view: TaskView;
  onOpenEvidence?: (file: FileRecord) => void;
}) {
  const [open, setOpen] = useState<string | null>(
    view.initialTestedRow ?? null,
  );
  return (
    <ul className={css.list}>
      {view.tested.map((item) => (
        <Row
          key={item.id}
          disc={<Disc state={item.state} />}
          name={<q>{item.title}</q>}
          meta={testedMeta(item)}
          open={open === item.id}
          onOpen={() => {
            setOpen(open === item.id ? null : item.id);
          }}
        >
          <Evidence item={item} view={view} onOpenEvidence={onOpenEvidence} />
        </Row>
      ))}
    </ul>
  );
}

export function TestedTab({ view }: { view: TaskView }) {
  if (!view.tested.length) {
    return <p className={css.empty}>None stated</p>;
  }
  return (
    <>
      <p className={css.testedSummary}>
        <span className={css.testedLabel}>Tested</span>
        <span className={css.testedFigure}>
          <Pips items={view.tested} />
          <bdi>{checkedWords(view.tested)}</bdi>
        </span>
      </p>
      <TestedRows view={view} />
    </>
  );
}
