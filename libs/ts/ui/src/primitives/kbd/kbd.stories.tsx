import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  createRovingFocus,
  createTypeahead,
  definePrimitive,
  isTypeaheadKey,
} from "@ui-sdk/core";
import { createParts } from "@ui-sdk/react/primitive";
import { Switch, SwitchThumb } from "@ui-sdk/react/switch";
import { Inbox, Keyboard, Search } from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Kbd, type KbdProps } from "./kbd";
import styles from "./kbd.stories.module.css";

type Platform = "mac" | "windows";

const searchShortcut = { parts: ["mod", "mod+k"], description: "Opens search" };
const inboxShortcut = {
  parts: ["g", "then", "i"],
  description: "Opens the Inbox",
};

const basicShortcuts = [
  searchShortcut,
  inboxShortcut,
  { parts: ["?"], description: "Lists the shortcuts" },
  { parts: ["Escape"], description: "Closes a panel" },
  { parts: ["ArrowUp", "ArrowDown"], description: "Moves through a list" },
];

const shortcuts: { parts: string[]; description: string; single?: boolean }[] =
  [
    searchShortcut,
    { ...inboxShortcut, single: true },
    { parts: ["g", "then", "a"], description: "Opens My agents", single: true },
    {
      parts: ["j", "and", "k"],
      description: "Move through a list",
      single: true,
    },
    { parts: ["Enter"], description: "Opens the item in focus" },
    {
      parts: ["/"],
      description: "Moves focus to the page's search",
      single: true,
    },
    { parts: ["1", "to", "9"], description: "Picks an option", single: true },
    { parts: ["?"], description: "Lists these shortcuts", single: true },
    { parts: ["Escape"], description: "Closes a panel, a menu or search" },
  ];

const labels: Record<string, { text: string; spoken?: string }> = {
  Escape: { text: "Esc", spoken: "Escape" },
  Enter: { text: "↵", spoken: "Enter" },
  ArrowUp: { text: "↑", spoken: "Up arrow" },
  ArrowDown: { text: "↓", spoken: "Down arrow" },
  "/": { text: "/", spoken: "Slash" },
  "?": { text: "?", spoken: "Question mark" },
};

function useKeyFeedback(singleKeys: boolean) {
  const specimen = useRef<HTMLDivElement>(null);
  const [pressed, setPressed] = useState<ReadonlySet<string>>(new Set());

  useEffect(() => {
    const owner = specimen.current?.ownerDocument;
    const view = owner?.defaultView;
    if (!owner || !view) return;
    const pointer = view.matchMedia("(pointer: fine)");
    const timers = new Map<string, number>();

    const clock = view;
    function dip(key: string) {
      clock.clearTimeout(timers.get(key));
      setPressed((previous) => new Set([...previous, key]));
      timers.set(
        key,
        clock.setTimeout(() => {
          timers.delete(key);
          setPressed((previous) => {
            const next = new Set(previous);
            next.delete(key);
            return next;
          });
        }, 140),
      );
    }

    function onKeyDown(event: KeyboardEvent) {
      const frame = specimen.current?.getBoundingClientRect();
      if (
        !pointer.matches ||
        !frame ||
        frame.bottom <= 0 ||
        frame.top >= clock.innerHeight ||
        event.isComposing
      ) {
        return;
      }

      const key = event.key;
      const modified = event.metaKey || event.ctrlKey;
      if (key === "Meta" || key === "Control") {
        dip("mod");
        return;
      }
      if (modified && key.toLowerCase() === "k") {
        event.preventDefault();
        dip("mod");
        dip("mod+k");
        return;
      }
      if (modified || event.altKey) return;

      const target = event.target;
      const editing =
        target instanceof HTMLElement &&
        (target.matches("input, textarea, select") || target.isContentEditable);
      if (editing && key !== "Escape") return;

      const digit = /^[1-9]$/.test(key);
      if (/^[a-z0-9/?]$/i.test(key)) {
        if (!singleKeys) return;
        if (key === "/") event.preventDefault();
        dip(digit ? "digit" : key.toLowerCase());
      } else if (key in labels) {
        dip(key);
      }
    }

    owner.addEventListener("keydown", onKeyDown);
    return () => {
      owner.removeEventListener("keydown", onKeyDown);
      for (const timer of timers.values()) view.clearTimeout(timer);
    };
  }, [singleKeys]);

  return {
    specimen,
    pressed,
    resetPresses: () => {
      setPressed(new Set());
    },
  };
}

function ShortcutKeys({
  parts,
  platform,
  pressed,
  ...cap
}: {
  parts: string[];
  platform: Platform;
  pressed: ReadonlySet<string>;
} & Pick<KbdProps, "hideOnTouch" | "variant">) {
  const mac = platform === "mac";
  const modifier = mac ? "⌘" : "Ctrl";
  const spokenModifier = mac ? "Command" : "Control";
  return (
    <span
      className={styles.keys}
      data-hide-on-touch={cap.hideOnTouch || undefined}
    >
      {parts.map((part) => {
        if (part === "then" || part === "and" || part === "to") {
          return (
            <span className={styles.separator} key={part}>
              {part}
            </span>
          );
        }

        let label = labels[part] ?? { text: part.toUpperCase() };
        if (part === "mod") label = { text: modifier, spoken: spokenModifier };
        if (part === "mod+k") label = { text: "K" };

        const key = part === "1" || part === "9" ? "digit" : part;
        return (
          <Kbd
            {...cap}
            key={part}
            label={label.spoken}
            pressed={pressed.has(key)}
          >
            {label.text}
          </Kbd>
        );
      })}
    </span>
  );
}

type KeyDisplay = Pick<
  Parameters<typeof ShortcutKeys>[0],
  "platform" | "pressed"
>;
type HintDisplay = KeyDisplay & { hideHints?: boolean };

const menuSpecimen = definePrimitive({
  name: "kbd-menu-specimen",
  state: () => ({ focused: null as string | null }),
  api: (context) => {
    const roving = createRovingFocus(context, {
      slot: "item",
      key: "focused",
      loop: () => true,
    });
    const typeahead = createTypeahead(500);

    return {
      roving,
      navigate(event: KeyboardEvent) {
        const item = event.target;
        if (!(item instanceof HTMLElement) || roving.keydown(event, item)) {
          return;
        }
        if (!isTypeaheadKey(event)) return;
        const items = roving.items();
        const index = typeahead(
          event.key,
          items.map(({ key }) => key),
          items.findIndex(({ el }) => el === item),
        );
        const match = items[index];
        if (match) roving.focus(match.key);
      },
    };
  },
  slots: (slot) => ({
    root: slot({
      role: "menu",
      keys: ["ArrowUp", "ArrowDown", "Home", "End", "typeahead"],
      on: {
        keydown: (event, { api }) => {
          api.navigate(event);
        },
      },
    }),
    item: slot<{ value: string }>({
      props: { value: "string" },
      role: "menuitem",
      focus: "roving",
      press: () => {},
      attrs: (state, part) => ({
        type: "button",
        tabindex: part.api.roving.tabIndex(state, part),
      }),
      bind: (el, part) => part.api.roving.bind(el, part),
    }),
  }),
});

const { Root: SpecimenMenu, Item: SpecimenMenuItem } = createParts(
  menuSpecimen,
  {
    root: "div",
    item: "button",
  },
);

const menuItems = [
  { title: "Search", icon: Search, parts: ["mod", "mod+k"] },
  { title: "Inbox", icon: Inbox, parts: ["g", "then", "i"] },
  { title: "Keyboard shortcuts", icon: Keyboard, parts: ["?"] },
];

function MenuExample({ hideHints, ...keys }: HintDisplay) {
  return (
    <SpecimenMenu aria-label="Help" className={styles.menu}>
      {menuItems.map(({ title, icon, parts }) => (
        <SpecimenMenuItem className={styles.menuItem} key={title} value={title}>
          <Icon icon={icon} />
          {title}
          <ShortcutKeys {...keys} parts={parts} hideOnTouch={hideHints} />
        </SpecimenMenuItem>
      ))}
    </SpecimenMenu>
  );
}

function Overview({ hideHints, ...keys }: HintDisplay) {
  return (
    <>
      <ul className={styles.basicList}>
        {basicShortcuts.map(({ parts, description }) => (
          <li key={description}>
            <ShortcutKeys {...keys} parts={parts} />
            <span>{description}</span>
          </li>
        ))}
      </ul>
      <div className={styles.context}>
        <p>In a menu row</p>
        <MenuExample {...keys} hideHints={hideHints} />
      </div>
      <div className={styles.context}>
        <p>In a tooltip</p>
        <div className={styles.tipExample}>
          <span className={styles.tipIcon}>
            <Icon icon={Search} />
          </span>
          <span className={styles.tip}>
            Search
            <ShortcutKeys
              {...keys}
              parts={["mod", "mod+k"]}
              variant="tooltip"
              hideOnTouch={hideHints}
            />
          </span>
        </div>
      </div>
    </>
  );
}

function ShortcutList({
  enabled,
  onEnabledChange,
  ...keys
}: KeyDisplay & {
  enabled: boolean;
  onEnabledChange: (enabled: boolean) => void;
}) {
  const id = useId();
  return (
    <section
      className={styles.shortcutSheet}
      aria-labelledby={`${id}-title`}
      data-single-keys={enabled ? "on" : "off"}
    >
      <h2 id={`${id}-title`}>Keyboard shortcuts</h2>
      <div className={styles.switchRow}>
        <div className={styles.switchText}>
          <label htmlFor={`${id}-switch`}>Single-key shortcuts</label>
          <small id={`${id}-description`}>
            Letters and numbers act as shortcuts.
          </small>
        </div>
        <Switch
          id={`${id}-switch`}
          aria-describedby={`${id}-description`}
          checked={enabled}
          onCheckedChange={onEnabledChange}
          className={styles.switch}
        >
          <SwitchThumb className={styles.thumb} />
        </Switch>
      </div>
      <dl className={styles.shortcuts}>
        {shortcuts.map(({ parts, description, single }) => (
          <div key={description} data-single={single || undefined}>
            <dt>
              <ShortcutKeys {...keys} parts={parts} />
            </dt>
            <dd>{description}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

function Specimen({
  mode,
  initialPlatform = "mac",
  initialEnabled = true,
  hideHints = false,
}: {
  mode: "overview" | "list";
  initialPlatform?: Platform;
  initialEnabled?: boolean;
  hideHints?: boolean;
}) {
  const [platform, setPlatform] = useState(initialPlatform);
  const [singleKeys, setSingleKeys] = useState(initialEnabled);
  const { specimen, pressed, resetPresses } = useKeyFeedback(singleKeys);
  const keys = { platform, pressed };
  let content: ReactNode;
  if (mode === "overview")
    content = <Overview {...keys} hideHints={hideHints} />;
  if (mode === "list") {
    content = (
      <ShortcutList
        {...keys}
        enabled={singleKeys}
        onEnabledChange={(enabled) => {
          resetPresses();
          setSingleKeys(enabled);
        }}
      />
    );
  }

  return (
    <div className={styles.specimen} ref={specimen}>
      <div className={styles.platform} role="group" aria-label="Keyboard">
        <button
          type="button"
          aria-pressed={platform === "mac"}
          onClick={() => {
            setPlatform("mac");
          }}
        >
          Mac
        </button>
        <button
          type="button"
          aria-pressed={platform === "windows"}
          onClick={() => {
            setPlatform("windows");
          }}
        >
          Windows
        </button>
      </div>
      <div className={styles.stage}>{content}</div>
    </div>
  );
}

const meta = {
  title: "Primitives/Kbd",
  component: Kbd,
  tags: ["autodocs"],
} satisfies Meta<typeof Kbd>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = { render: () => <Specimen mode="overview" /> };
export const Windows: Story = {
  render: () => <Specimen mode="overview" initialPlatform="windows" />,
};
export const ShortcutsList: Story = { render: () => <Specimen mode="list" /> };
export const SingleKeysOff: Story = {
  render: () => <Specimen mode="list" initialEnabled={false} />,
};
export const DesktopOnlyHints: Story = {
  render: () => <Specimen mode="overview" hideHints />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
