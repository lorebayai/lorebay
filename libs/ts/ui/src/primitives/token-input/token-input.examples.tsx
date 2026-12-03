import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { userEvent, within } from "storybook/test";
import { Avatar, AvatarFallback } from "../avatar";
import { Button } from "../button";
import { Kbd } from "../kbd";
import {
  createTriggerMenuController,
  TriggerMenu,
  TriggerMenuContent,
  TriggerMenuEmpty,
  TriggerMenuItem,
  TriggerMenuLabel,
  TriggerMenuList,
  TriggerMenuSeparator,
  TriggerMenuStatus,
  TriggerMenuUnavailable,
  type TriggerDefinition,
  type TriggerMenuController,
  type TriggerMenuDataItem,
} from "../trigger-menu";
import { matchesPersonName } from "../trigger-menu/trigger-menu.examples";
import {
  createTokenInputController,
  TokenInput,
  TokenInputEditor,
  TokenInputFooter,
  toLabel,
  type TokenInputValue,
} from "./index";
import styles from "./token-input.stories.module.css";

export const phoneGlobals = { viewport: { value: "phone", isRotated: false } };
export const commentLabel = "Comment on Refund policy";
export const draftStart = "Looks good to me. ";
export const acceptedDraft: TokenInputValue = [
  draftStart,
  { type: "mention", value: "dana", label: "@Dana Brooks" },
  " can you sign off on the cap?",
];
export const worstPerson = "Maximiliana Oyelaran-Featherstonehaugh";
export const worstSpace = "Customer Support and Operations (EMEA, APAC)";

export type MentionPerson = TriggerMenuDataItem & {
  label: string;
  detail?: string;
};
export type MentionExclusion = { name: string; content: ReactNode };

const mentionQueryLength = 50;

function endsUnmatchedQuery(query: string, people: readonly MentionPerson[]) {
  return (
    /[ \u00a0]$/u.test(query) &&
    !people.some(({ label }) => matchesPersonName(label, query))
  );
}

function PersonLabel({
  person,
  phone,
}: {
  person: MentionPerson;
  phone: boolean;
}) {
  return (
    <>
      <Avatar
        className={phone ? styles.phoneFace : undefined}
        size="sm"
        variant={person.disabled ? "hollow" : "default"}
        aria-hidden="true"
      >
        <AvatarFallback>{Array.from(person.label)[0]}</AvatarFallback>
      </Avatar>
      <span className={styles.optionCopy}>
        <span className={styles.name}>{person.label}</span>
        {person.detail && (
          <span className={styles.detail}>{person.detail}</span>
        )}
      </span>
    </>
  );
}

function MentionPopup({
  people,
  exclusions,
  space,
  phone,
  anchor,
  controller,
  onOpen,
}: {
  people: readonly MentionPerson[];
  exclusions: readonly MentionExclusion[];
  space: string;
  phone: boolean;
  anchor: HTMLDivElement | null;
  controller: TriggerMenuController;
  onOpen: () => void;
}) {
  const [query, setQuery] = useState("");
  const exclusion = query.trim()
    ? exclusions.find(({ name }) => matchesPersonName(name, query))
    : undefined;
  const unavailable = people.filter(
    (person) => person.disabled && matchesPersonName(person.label, query),
  );
  const available = people.filter((person) => !person.disabled);
  const matchingPeople =
    unavailable.length +
    available.filter(({ label }) => matchesPersonName(label, query)).length;
  const triggers: TriggerDefinition[] = [
    {
      char: "@",
      type: "mention",
      spaces: 2,
      maxLength: mentionQueryLength,
      items: available,
      filter: (item, value) => matchesPersonName(item.label, value),
      insert: (item) => ({
        type: "mention",
        value: item.value,
        label: `@${item.label}`,
      }),
    },
  ];

  return (
    <TriggerMenu
      controller={controller}
      triggers={triggers}
      onOpenChange={(open) => {
        if (open) onOpen();
      }}
      onQueryChange={(value, details) => {
        setQuery(value);
        if (endsUnmatchedQuery(value, people)) {
          controller.close({ reason: "input-change", event: details.event });
        }
      }}
    >
      <TriggerMenuContent
        variant={phone ? "phone" : "default"}
        anchor={phone ? anchor : undefined}
      >
        <TriggerMenuLabel>Mention someone in {space}</TriggerMenuLabel>
        <TriggerMenuList
          aria-label="People to mention"
          tabIndex={phone && matchingPeople > 4 ? 0 : undefined}
        >
          {({ items }) => (
            <>
              {items.map((item) => {
                if (typeof item === "string" || !("value" in item)) return null;
                const person = available.find(
                  (entry) => entry.value === item.value,
                );
                if (!person) return null;
                return (
                  <TriggerMenuItem
                    key={person.value}
                    value={person.value}
                    label={person.label}
                  >
                    <PersonLabel person={person} phone={phone} />
                  </TriggerMenuItem>
                );
              })}
              {unavailable.map((person) => (
                <TriggerMenuUnavailable key={person.value} variant="multiline">
                  <PersonLabel person={person} phone={phone} />
                </TriggerMenuUnavailable>
              ))}
            </>
          )}
        </TriggerMenuList>
        {exclusion && matchingPeople > 0 && (
          <>
            <TriggerMenuSeparator />
            <div className={styles.note}>{exclusion.content}</div>
          </>
        )}
        <TriggerMenuEmpty>
          {({ query: value }) =>
            unavailable.length > 0 ? null : exclusion ? (
              <div className={styles.exclusion}>{exclusion.content}</div>
            ) : (
              <>
                No one in {space} named ‘{value.trim()}’
              </>
            )
          }
        </TriggerMenuEmpty>
      </TriggerMenuContent>
      <TriggerMenuStatus />
    </TriggerMenu>
  );
}

export function MentionComposer({
  people,
  exclusions,
  space,
  phone = false,
  disabled,
  defaultValue,
  avatar,
  reply,
  focusRef,
  onSend,
}: {
  people: readonly MentionPerson[];
  exclusions: readonly MentionExclusion[];
  space: string;
  phone?: boolean;
  disabled?: boolean;
  defaultValue?: TokenInputValue;
  avatar?: ReactNode;
  reply?: ReactNode;
  focusRef?: (element: HTMLElement | null) => void;
  onSend: (text: string) => void | Promise<void>;
}) {
  const [input] = useState(createTokenInputController);
  const [menu] = useState(createTriggerMenuController);
  const dismissedStart = useRef<number | null>(null);
  const [field, setField] = useState<HTMLDivElement | null>(null);
  const sending = useRef(false);
  const [pending, setPending] = useState(false);
  const [failed, setFailed] = useState(false);
  const [canSend, setCanSend] = useState(() =>
    Boolean(defaultValue && toLabel(defaultValue).trim()),
  );

  const openAtCaret = useCallback(
    (event?: Event) => {
      const { editor } = input;
      if (menu.isOpen() || editor.composing()) return;
      const selection = editor.selection();
      if (!selection || selection.start !== selection.end) return;
      const before = editor.textBefore(mentionQueryLength + 1);
      if (!before) return;
      const at = before.text.lastIndexOf("@");
      if (at < 0 || before.offset + at === dismissedStart.current) return;
      if (endsUnmatchedQuery(before.text.slice(at + 1), people)) return;
      menu.setOpen(true, { reason: "caret-move", event });
    },
    [input, menu, people],
  );

  useEffect(
    () =>
      input.editor.subscribe((edit) => {
        const start = dismissedStart.current;
        if (edit.type === "selection") {
          // The menu processes the new selection before reopening at its new match.
          queueMicrotask(() => {
            openAtCaret();
          });
        } else if (
          edit.type === "input" &&
          start !== null &&
          edit.range.start <= start
        ) {
          dismissedStart.current =
            edit.range.end > start
              ? null
              : start +
                edit.inserted.length -
                (edit.range.end - edit.range.start);
        }
      }),
    [input, openAtCaret],
  );

  async function send(value: TokenInputValue) {
    const text = toLabel(value).replace(/\r\n?/gu, "\n").trim();
    if (!text || sending.current) return;
    sending.current = true;
    setPending(true);
    setFailed(false);
    try {
      await onSend(text);
      sending.current = false;
      dismissedStart.current = null;
      input.clear();
      input.focus();
    } catch {
      setFailed(true);
    } finally {
      sending.current = false;
      setPending(false);
    }
  }

  return (
    <div className={styles.composer}>
      {avatar}
      <div ref={setField} className={styles.field}>
        {reply}
        <TokenInput
          variant={phone ? "phone" : "default"}
          controller={input}
          defaultValue={defaultValue}
          disabled={disabled}
          onValueChange={(value, details) => {
            if (sending.current) {
              details.cancel();
              return;
            }
            setCanSend(Boolean(toLabel(value).trim()));
          }}
        >
          <TokenInputEditor
            ref={focusRef}
            aria-label={commentLabel}
            placeholder="Write a comment; @ mentions a teammate"
            onPointerUp={(event) => {
              openAtCaret(event.nativeEvent);
            }}
            onKeyDownCapture={(event) => {
              if (event.nativeEvent.isComposing || input.editor.composing())
                return;
              if (event.key === "Escape" && menu.isOpen()) {
                dismissedStart.current = menu.getMatch()?.start ?? null;
              }
              if (
                event.key === "Enter" &&
                (event.metaKey || event.ctrlKey) &&
                !menu.isOpen()
              ) {
                event.preventDefault();
                void send(input.getValue());
              }
            }}
          />
          <TokenInputFooter>
            {!phone && (
              <span className={styles.shortcut}>
                <Kbd label="Command or Control">⌘</Kbd>
                <Kbd label="Enter">↵</Kbd> posts
              </span>
            )}
            <Button
              variant="primary"
              size={phone ? "touch" : "sm"}
              disabled={disabled || pending || !canSend}
              onMouseDown={(event) => {
                event.preventDefault();
              }}
              onClick={() => {
                void send(input.getValue());
              }}
            >
              {pending ? "Sending" : "Post comment"}
            </Button>
          </TokenInputFooter>
          {failed && <p role="status">Couldn't send. Try again.</p>}
          <MentionPopup
            people={people}
            exclusions={exclusions}
            space={space}
            phone={phone}
            anchor={field}
            controller={menu}
            onOpen={() => {
              dismissedStart.current = null;
            }}
          />
        </TokenInput>
      </div>
    </div>
  );
}

export function KeyboardHelp() {
  return (
    <p className={styles.keyboardHelp}>
      Type @, then <Kbd label="Arrow up">↑</Kbd>
      <Kbd label="Arrow down">↓</Kbd>
      {" and "}
      <Kbd label="Enter">↵</Kbd> or <Kbd>Tab</Kbd> to pick; <Kbd>Esc</Kbd>
      {" keeps the text. "}
      <Kbd label="Backspace">⌫</Kbd> after a pill selects it; again removes it.
    </p>
  );
}

export function typeMention(query: string, lead = "") {
  return async ({ canvasElement }: { canvasElement: HTMLElement }) => {
    const editor = within(canvasElement).getByRole("textbox", {
      name: commentLabel,
    });
    await userEvent.type(editor, `${lead}@${query}`);
  };
}
