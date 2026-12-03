import { createMenuController } from "@ui-sdk/react/menu";
import {
  Bot,
  ChevronLeft,
  Coins,
  House,
  Inbox,
  Layers,
  Newspaper,
  Tag,
  Target,
  UserRound,
  Wrench,
} from "lucide-react";
import { Fragment, useId, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Avatar, AvatarFallback } from "../avatar";
import { Badge } from "../badge";
import { Button } from "../button";
import { Card } from "../card";
import {
  Drawer,
  DrawerBackdrop,
  DrawerContent,
  DrawerHandle,
  DrawerTitle,
  DrawerTrigger,
} from "../drawer";
import { Link } from "../link";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
} from "../menu";
import { Tile } from "../tile";
import { Tray, TrayHeader } from "../tray";
import {
  ChoiceChip,
  FilterChip,
  MoreFiltersChip,
  ToggleChips,
} from "./toggle-chips";
import styles from "./toggle-chips-stories.module.css";

export type GoalExample = {
  name: string;
  space: string;
  owner: string;
  agent: string;
  state: "on" | "risk" | "off";
  passed: number;
  says: number;
  failed: number;
  total: number;
  due: string;
};

type Field = "space" | "owner" | "health" | "due" | "agent" | "requests";
type Filters = Partial<Record<Field, string>>;
type Option = { value: string; label: string; mark?: ReactNode };
type Fields = Record<
  Field,
  {
    label: string;
    options: Option[];
    matches: (goal: GoalExample, value: string) => boolean;
  }
>;

const primaryFields = ["space", "owner", "health", "due"] as const;
const sheetFields = [
  "space",
  "health",
  "owner",
  "due",
  "agent",
  "requests",
] as const;
const reasons = ["Wrong amount", "Not now", "Ask Dana first", "Other"] as const;
const longPerson = "Maximiliana Oyelaran-Featherstonehaugh";
const longSpace = "Customer Support and Operations (EMEA, APAC)";
const longGoal =
  "Crew launch for every reseller in the Americas, EMEA and APAC";

const sampleGoals: GoalExample[] = [
  {
    name: "Crew launch",
    space: "research",
    owner: "Elena Ortiz",
    agent: "Harbor",
    state: "off",
    passed: 1,
    says: 1,
    failed: 1,
    total: 4,
    due: "Dec 12",
  },
  {
    name: "Vendor payments",
    space: "ops",
    owner: "Dana Brooks",
    agent: "Scout",
    state: "risk",
    passed: 2,
    says: 0,
    failed: 0,
    total: 5,
    due: "Dec 5",
  },
  {
    name: "Crew pricing page",
    space: "crew",
    owner: "Priya Nair",
    agent: "Quill",
    state: "risk",
    passed: 1,
    says: 1,
    failed: 0,
    total: 3,
    due: "Dec 10",
  },
  {
    name: "Q4 customer stories",
    space: "research",
    owner: "Miles Carter",
    agent: "Harbor",
    state: "on",
    passed: 3,
    says: 0,
    failed: 0,
    total: 4,
    due: "Nov 27",
  },
  {
    name: "Customer interview round",
    space: "research",
    owner: "Elena Ortiz",
    agent: "Tide",
    state: "on",
    passed: 4,
    says: 0,
    failed: 0,
    total: 5,
    due: "Nov 30",
  },
  {
    name: "Crew launch webinar",
    space: "crew",
    owner: "Priya Nair",
    agent: "Quill",
    state: "on",
    passed: 2,
    says: 1,
    failed: 0,
    total: 3,
    due: "Dec 1",
  },
];

const spaces = [
  { id: "research", name: "Customer research", tint: 1 },
  { id: "ops", name: "Ops & support", tint: 2 },
  { id: "crew", name: "Crew launch", tint: 3 },
] as const;
const agents = [
  { name: "Scout", tint: 2 },
  { name: "Harbor", tint: 3 },
  { name: "Quill", tint: 1 },
  { name: "Tide", tint: 1 },
] as const;
const spaceIcons: Partial<Record<string, typeof Wrench>> = {
  ops: Wrench,
  finance: Coins,
  pricing: Tag,
};
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const health = { on: "On track", risk: "At risk", off: "Off track" };
const initialFilters = {
  set: { space: "research" },
  unset: {},
  none: { space: "research", health: "risk" },
};

function goalsLabel(count: number) {
  return `${String(count)} ${count === 1 ? "goal" : "goals"}`;
}

function withValue(filters: Filters, field: Field, value?: string) {
  return { ...filters, [field]: filters[field] === value ? undefined : value };
}

function goalDay(date: string) {
  const [month, day] = date.split(" ");
  return (month === "Dec" ? 1200 : 1100) + Number(day);
}

function healthDot(state: string) {
  return <span className={styles.dot} data-health={state} />;
}

function fieldsFor(
  goals: readonly GoalExample[],
  spaceData: ReadonlyArray<{ id: string; name: string; tint: 1 | 2 | 3 }>,
  agentData: ReadonlyArray<{ name: string; tint: 1 | 2 | 3 }>,
  worst: boolean,
): Fields {
  return {
    space: {
      label: "Space",
      options: spaceData.map(({ id, name, tint }) => ({
        value: id,
        label: worst && id === "research" ? longSpace : name,
        mark: (
          <Tile icon={spaceIcons[id] ?? Layers} tone={tones[tint]} size="xs" />
        ),
      })),
      matches: (goal, value) => goal.space === value,
    },
    owner: {
      label: "Owner",
      options: [...new Set(goals.map(({ owner }) => owner))].map((owner) => ({
        value: owner,
        label: worst && owner === "Elena Ortiz" ? longPerson : owner,
        mark: (
          <Avatar size="xs">
            <AvatarFallback>{owner[0]}</AvatarFallback>
          </Avatar>
        ),
      })),
      matches: (goal, value) => goal.owner === value,
    },
    health: {
      label: "Health",
      options: Object.entries(health).map(([value, label]) => ({
        value,
        label,
        mark: healthDot(value),
      })),
      matches: (goal, value) => goal.state === value,
    },
    due: {
      label: "Due",
      options: [
        { value: "week", label: "This week" },
        { value: "month", label: "This month" },
        { value: "next", label: "Next month" },
      ],
      matches: (goal, value) =>
        value === "next"
          ? goalDay(goal.due) >= 1201
          : goalDay(goal.due) <= (value === "week" ? 1128 : 1130),
    },
    agent: {
      label: "Agent",
      options: agentData.map(({ name, tint }) => ({
        value: name,
        label: name,
        mark: <Tile letter={name.slice(0, 1)} tone={tones[tint]} size="xs" />,
      })),
      matches: (goal, value) => goal.agent === value,
    },
    requests: {
      label: "Has requests",
      options: [{ value: "yes", label: "Has requests" }],
      matches: (goal) =>
        goal.name === "Customer interview round" ||
        goal.name === "Vendor payments",
    },
  };
}

type FilterExampleProps = {
  state?: keyof typeof initialFilters;
  mode?: "desktop" | "phone";
  defaultOpen?: "space" | "more";
  worst?: boolean;
  goals?: readonly GoalExample[];
  spaces?: Parameters<typeof fieldsFor>[1];
  agents?: Parameters<typeof fieldsFor>[2];
  renderGoal?: (goal: GoalExample) => ReactNode;
  renderPhone?: (body: ReactNode) => ReactNode;
};

export function GoalFiltersExample({
  state = "set",
  mode = "desktop",
  defaultOpen,
  renderPhone,
  worst = false,
  goals = sampleGoals,
  spaces: spaceData = spaces,
  agents: agentData = agents,
  renderGoal = (goal) => (
    <div className={styles.goalSample}>
      <span>
        <b>{goal.name}</b>
        <small>
          {goal.space} · {goal.owner} · due {goal.due}
        </small>
      </span>
      <span className={styles.sampleHealth}>
        {healthDot(goal.state)}
        {health[goal.state]}
      </span>
      <progress
        aria-label={`Checks for ${goal.name}`}
        max={goal.total}
        value={goal.passed}
      />
      <span className={styles.count}>
        {goal.passed} of {goal.total}
      </span>
    </div>
  ),
}: FilterExampleProps) {
  const [committed, setCommitted] = useState<Filters>(initialFilters[state]);
  const [draft, setDraft] = useState<Filters>(committed);
  const [sheetOpen, setSheetOpen] = useState(
    mode === "phone" && Boolean(defaultOpen),
  );
  const [menu, setMenu] = useState<Field | "more" | undefined>(
    mode === "desktop" ? defaultOpen : undefined,
  );
  const [agentShown, setAgentShown] = useState(false);
  const [agentMenu] = useState(() => createMenuController());
  const [moreMenu] = useState(() => createMenuController());
  const [sheetField, setSheetField] = useState<Field>(
    defaultOpen === "more" ? "agent" : "space",
  );
  const spaceRef = useRef<HTMLButtonElement>(null);
  const agentRef = useRef<HTMLButtonElement>(null);
  const moreRef = useRef<HTMLButtonElement>(null);
  const drawerOrigin = useRef<HTMLElement | null>(null);
  const sheetFirstChoice = useRef<HTMLButtonElement>(null);
  const sheetSections = useRef<HTMLDivElement>(null);
  const fields = fieldsFor(goals, spaceData, agentData, worst);
  const phone = mode === "phone";
  const size = phone ? "phone" : "default";

  const filtered = (filters: Filters) =>
    goals.filter((goal) =>
      sheetFields.every((field) => {
        const value = filters[field];
        return value == null || fields[field].matches(goal, value);
      }),
    );
  const countIf = (filters: Filters, field: Field, value: string) =>
    filtered({ ...filters, [field]: value }).length;
  const shown = filtered(committed);
  const draftCount = filtered(draft).length;
  const hasFilters = sheetFields.some((field) => committed[field] != null);
  const extraCount =
    Number(committed.agent != null) + Number(committed.requests != null);
  const visibleFields: Field[] = [...primaryFields];
  if (committed.agent || (!phone && agentShown)) visibleFields.push("agent");
  if (committed.requests) visibleFields.push("requests");

  function clearAll() {
    spaceRef.current?.focus({ preventScroll: true });
    setCommitted({});
    setAgentShown(false);
  }

  function startSheet(field: Field, origin: HTMLElement) {
    drawerOrigin.current = origin;
    setSheetField(field);
  }

  function valueText(field: Field, value: string) {
    return fields[field].options.find((option) => option.value === value);
  }

  function chip(field: Field) {
    const value = committed[field];
    const option = value ? valueText(field, value) : undefined;
    return (
      <FilterChip
        ref={
          field === "space"
            ? spaceRef
            : field === "agent"
              ? agentRef
              : undefined
        }
        size={size}
        label={fields[field].label}
        value={field === "requests" ? undefined : option?.label}
        leading={option?.mark}
        onClear={
          value != null
            ? () => {
                setCommitted((previous) => withValue(previous, field));
                if (field === "agent") setAgentShown(false);
                if (field === "agent" || field === "requests")
                  moreRef.current?.focus({ preventScroll: true });
              }
            : undefined
        }
        render={
          phone ? (
            <DrawerTrigger
              onClick={(event) => {
                startSheet(field, event.currentTarget);
              }}
            />
          ) : (
            <MenuTrigger />
          )
        }
      />
    );
  }

  const row = (
    <ToggleChips
      className={phone ? styles.strip : undefined}
      variant={phone ? "scroll" : "wrap"}
      role="group"
      aria-label="Filters"
    >
      {visibleFields.map((field) =>
        phone ? (
          <Fragment key={field}>{chip(field)}</Fragment>
        ) : field === "requests" ? (
          <FilterChip
            key={field}
            label={fields.requests.label}
            onClick={(event) => {
              const trigger = moreRef.current;
              if (!trigger) return;
              trigger.focus({ preventScroll: true });
              void moreMenu.open({
                anchor: trigger,
                event: event.nativeEvent,
                focus: "first",
              });
            }}
            aria-haspopup="menu"
            aria-expanded={menu === "more"}
            onClear={() => {
              setCommitted((previous) => withValue(previous, "requests"));
              moreRef.current?.focus({ preventScroll: true });
            }}
          />
        ) : (
          <Menu
            key={field}
            controller={field === "agent" ? agentMenu : undefined}
            presentation="popover"
            open={menu === field}
            onOpenChange={(open) => {
              setMenu((active) =>
                open ? field : active === field ? undefined : active,
              );
            }}
          >
            {chip(field)}
            <MenuContent
              className={styles.menu}
              aria-label={fields[field].label}
            >
              <MenuGroup>
                <MenuGroupLabel className={styles.menuHeading}>
                  {fields[field].label}
                </MenuGroupLabel>
                <MenuRadioGroup
                  value={committed[field] ?? null}
                  onValueChange={(value) => {
                    setCommitted((previous) =>
                      withValue(previous, field, value),
                    );
                  }}
                >
                  {fields[field].options.map(({ value, label, mark }) => (
                    <MenuRadioItem
                      key={value}
                      value={value}
                      label={label}
                      aria-label={`${label}, ${goalsLabel(countIf(committed, field, value))}`}
                      closeOnSelect
                      className={styles.menuItem}
                      onClick={() => {
                        if (committed[field] === value)
                          setCommitted((previous) =>
                            withValue(previous, field),
                          );
                      }}
                      onKeyDown={(event) => {
                        if (
                          committed[field] === value &&
                          (event.key === "Enter" || event.key === " ")
                        ) {
                          setCommitted((previous) =>
                            withValue(previous, field),
                          );
                        }
                      }}
                    >
                      <MenuOption
                        label={label}
                        mark={mark}
                        count={countIf(committed, field, value)}
                        checked
                      />
                    </MenuRadioItem>
                  ))}
                </MenuRadioGroup>
              </MenuGroup>
            </MenuContent>
          </Menu>
        ),
      )}
      {phone ? (
        <MoreFiltersChip
          ref={moreRef}
          label="More filters"
          count={extraCount}
          size={size}
          render={
            <DrawerTrigger
              onClick={(event) => {
                startSheet("agent", event.currentTarget);
              }}
            />
          }
        />
      ) : (
        <Menu
          controller={moreMenu}
          presentation="popover"
          open={menu === "more"}
          onOpenChange={(open) => {
            setMenu((active) =>
              open ? "more" : active === "more" ? undefined : active,
            );
          }}
        >
          <MoreFiltersChip
            ref={moreRef}
            label="More filters"
            count={extraCount}
            render={<MenuTrigger />}
          />
          <MenuContent className={styles.menu} aria-label="More filters">
            <MenuItem
              value="agent"
              aria-label={`Agent, ${String(agentData.length)} agents`}
              className={styles.menuItem}
              onSelect={(event) => {
                setAgentShown(true);
                requestAnimationFrame(() => {
                  const trigger = agentRef.current;
                  if (!trigger) return;
                  trigger.focus({ preventScroll: true });
                  void agentMenu.open({
                    anchor: trigger,
                    event,
                    focus: "first",
                  });
                });
              }}
            >
              <MenuOption
                label="Agent"
                mark={<Icon icon={Bot} />}
                count={agentData.length}
              />
            </MenuItem>
            <MenuCheckboxItem
              value="requests"
              checked={committed.requests != null}
              onCheckedChange={(checked) => {
                setCommitted((previous) =>
                  withValue(previous, "requests", checked ? "yes" : undefined),
                );
              }}
              aria-label={`Has requests, ${goalsLabel(countIf(committed, "requests", "yes"))}`}
              closeOnSelect
              className={styles.menuItem}
            >
              <MenuOption
                label="Has requests"
                mark={<Icon icon={Inbox} />}
                count={countIf(committed, "requests", "yes")}
                checked
              />
            </MenuCheckboxItem>
          </MenuContent>
        </Menu>
      )}
      {!phone && hasFilters && (
        <Button
          className={styles.clearAll}
          variant="ghost"
          size="sm"
          onClick={clearAll}
        >
          Clear all
        </Button>
      )}
    </ToggleChips>
  );

  const countLine = (
    <p className={styles.line}>
      <span role="status">
        {hasFilters ? (
          <>
            <b>{shown.length}</b> of <b>{goals.length}</b> goals shown
          </>
        ) : (
          <>
            <b>{goals.length}</b> goals
          </>
        )}
      </span>
      {hasFilters && (
        <>
          {" "}
          · <InlineAction onClick={clearAll}>Clear</InlineAction>
        </>
      )}
    </p>
  );
  const results = (
    <div className={styles.results}>
      {shown.length ? (
        shown.map((goal) => (
          <div key={goal.name} className={styles.resultRow}>
            {renderGoal({
              ...goal,
              name: worst && goal.name === "Crew launch" ? longGoal : goal.name,
              space: valueText("space", goal.space)?.label ?? goal.space,
              owner:
                valueText("owner", goal.owner)?.label.split(" ")[0] ??
                goal.owner,
            })}
          </div>
        ))
      ) : (
        <p className={styles.none}>No goals match these filters.</p>
      )}
    </div>
  );

  if (!phone) {
    return (
      <div className={styles.stage}>
        <Tray>
          <TrayHeader icon={Target} heading={<h2>Goals</h2>} />
          <Card className={styles.goals}>
            {row}
            {countLine}
            {results}
          </Card>
        </Tray>
      </div>
    );
  }

  const phoneBody = (
    <>
      {row}
      {countLine}
      <Card className={styles.phoneResults}>{results}</Card>
    </>
  );
  return (
    <Drawer
      side="bottom"
      driver="pointer"
      open={sheetOpen}
      onOpenChange={(open) => {
        if (open) setDraft(committed);
        setSheetOpen(open);
      }}
    >
      {renderPhone ? (
        renderPhone(
          <div className={styles.phoneBody} data-embedded>
            {phoneBody}
          </div>,
        )
      ) : (
        <PhoneFrame>{phoneBody}</PhoneFrame>
      )}
      <DrawerBackdrop />
      <DrawerContent
        className={styles.drawer}
        initialFocus={() => sheetFirstChoice.current}
        finalFocus={() =>
          drawerOrigin.current?.isConnected
            ? drawerOrigin.current
            : moreRef.current
        }
        onFocusCapture={(event) => {
          const scroll = sheetSections.current;
          const section = sheetFirstChoice.current?.closest("section");
          if (event.target !== event.currentTarget || !scroll || !section)
            return;
          const visible = scroll.getBoundingClientRect();
          const target = section.getBoundingClientRect();
          scroll.scrollTop +=
            Math.min(0, target.top - visible.top) +
            Math.max(0, target.bottom - visible.bottom);
        }}
      >
        <DrawerHandle
          className={styles.handle}
          aria-label="Filters sheet handle"
        />
        <div className={styles.sheetHeading}>
          <DrawerTitle className={styles.sheetTitle}>Filters</DrawerTitle>
          <InlineAction
            onClick={() => {
              setDraft({});
            }}
          >
            Clear all
          </InlineAction>
        </div>
        <div className={styles.sections} ref={sheetSections}>
          {sheetFields.map((field) => {
            const description =
              field === "requests" ? "Requests" : fields[field].label;
            return (
              <section key={field} className={styles.section}>
                <p>{description}</p>
                <ToggleChips
                  role="group"
                  aria-label={description}
                  className={styles.sheetChoices}
                >
                  {fields[field].options.map(
                    ({ value, label, mark }, index) => {
                      const count = countIf(draft, field, value);
                      return (
                        <ChoiceChip
                          key={value}
                          ref={
                            field === sheetField && index === 0
                              ? sheetFirstChoice
                              : undefined
                          }
                          size="phone"
                          leading={field === "health" ? mark : undefined}
                          count={count}
                          aria-label={`${label}, ${goalsLabel(count)}`}
                          pressed={draft[field] === value}
                          onPressedChange={() => {
                            setDraft((previous) =>
                              withValue(previous, field, value),
                            );
                          }}
                        >
                          {label}
                        </ChoiceChip>
                      );
                    },
                  )}
                </ToggleChips>
              </section>
            );
          })}
        </div>
        <Button
          variant="primary"
          size="touch"
          disabled={draftCount === 0}
          focusableWhenDisabled
          onClick={() => {
            setCommitted(draft);
            setSheetOpen(false);
          }}
        >
          {draftCount ? `Show ${goalsLabel(draftCount)}` : "No goals match"}
        </Button>
      </DrawerContent>
    </Drawer>
  );
}

function MenuOption({
  label,
  mark,
  count,
  checked,
}: {
  label: string;
  mark?: ReactNode;
  count: number;
  checked?: boolean;
}) {
  return (
    <>
      {mark && (
        <span className={styles.menuMark} aria-hidden="true">
          {mark}
        </span>
      )}
      <span className={styles.menuLabel} title={label}>
        {label}
      </span>{" "}
      <span className={styles.count} aria-hidden="true">
        {count}
      </span>
      {checked ? (
        <MenuItemIndicator keepMounted />
      ) : (
        <span className={styles.checkSlot} />
      )}
    </>
  );
}

function InlineAction({
  children,
  onClick,
}: {
  children: ReactNode;
  onClick: () => void;
}) {
  return (
    <Link
      className={styles.inlineAction}
      render={<button type="button" />}
      onClick={onClick}
    >
      {children}
    </Link>
  );
}

const phoneTabs = [
  { label: "Home", icon: House },
  { label: "Inbox", icon: Inbox },
  { label: "Feed", icon: Newspaper },
  { label: "Spaces", icon: Layers },
  { label: "Me", icon: UserRound },
];

function PhoneFrame({ children }: { children: ReactNode }) {
  return (
    <div className={styles.phone}>
      <header className={styles.phoneHeader}>
        <span>
          <Icon icon={ChevronLeft} />
          Home
        </span>
        <h2>Goals</h2>
      </header>
      <main className={styles.phoneBody}>{children}</main>
      <footer className={styles.phoneTabs}>
        {phoneTabs.map(({ label, icon }) => (
          <span key={label}>
            <Icon icon={icon} size="md" />
            {label}
            {label === "Inbox" && (
              <Badge size="sm" className={styles.badge}>
                3
              </Badge>
            )}
          </span>
        ))}
      </footer>
    </div>
  );
}

export function DeclineExample({
  worst = false,
  selected = false,
  agent = "Scout",
  request,
  result,
}: {
  worst?: boolean;
  selected?: boolean;
  agent?: string;
  request?: ReactNode;
  result?: ReactNode;
}) {
  const [picked, setPicked] = useState<string[]>(
    selected ? [reasons[0], reasons[3]] : [],
  );
  const [note, setNote] = useState("");
  const [declined, setDeclined] = useState(false);
  const heading = useId();
  const noteRef = useRef<HTMLTextAreaElement>(null);
  const firstChip = useRef<HTMLButtonElement>(null);
  const undoRef = useRef<HTMLButtonElement>(null);
  const visibleReasons = worst
    ? [
        "The amount doesn't match the October purchase order",
        "Not now",
        `Ask ${longPerson} first`,
        "Other",
      ]
    : reasons;
  const outcome = [
    ...visibleReasons.filter(
      (label) => label !== "Other" && picked.includes(label),
    ),
    note.trim(),
  ]
    .filter(Boolean)
    .join(", ");

  function activateReason(label: string, pressed: boolean) {
    setPicked((previous) =>
      pressed
        ? [...previous, label]
        : previous.filter((item) => item !== label),
    );
    if (label === "Other" && pressed) noteRef.current?.focus();
  }

  return (
    <div className={styles.stage}>
      <Tray>
        <TrayHeader heading={<h2>{agent}'s approval</h2>} icon={Coins} />
        <Card className={styles.decline}>
          {declined ? (
            <div className={styles.declined}>
              {result ?? <span>Declined</span>}
              <span role="status">
                {outcome
                  ? `${agent} sees why: ${outcome}.`
                  : `${agent} sees you declined.`}
              </span>
              <button
                ref={undoRef}
                className={styles.inlineAction}
                type="button"
                onClick={() => {
                  setDeclined(false);
                  setNote("");
                  requestAnimationFrame(() => firstChip.current?.focus());
                }}
              >
                Undo
              </button>
            </div>
          ) : (
            <>
              <div className={styles.request}>
                {request ?? (
                  <div className={styles.approvalSample}>
                    <Tile letter="L" tone="tint-2" />
                    <span>
                      <small>
                        <b>{agent}</b> asks you to approve · Ops & support
                      </small>
                      Pay Tidewater Print for October?
                    </span>
                    <b>$1,240</b>
                  </div>
                )}
              </div>
              <p id={heading} className={styles.why}>
                Why decline?
              </p>
              <ToggleChips aria-labelledby={heading} role="group">
                {visibleReasons.map((label, index) => (
                  <ChoiceChip
                    key={label}
                    ref={index === 0 ? firstChip : undefined}
                    pressed={picked.includes(label)}
                    onPressedChange={(pressed) => {
                      activateReason(label, pressed);
                    }}
                  >
                    {label}
                  </ChoiceChip>
                ))}
              </ToggleChips>
              <textarea
                ref={noteRef}
                className={styles.note}
                rows={2}
                aria-label={`Note for ${agent}`}
                placeholder={`Add a note for ${agent}`}
                value={note}
                onChange={(event) => {
                  setNote(event.target.value);
                }}
              />
              <div className={styles.actions}>
                <Button
                  variant="primary"
                  onClick={() => {
                    setDeclined(true);
                    requestAnimationFrame(() => undoRef.current?.focus());
                  }}
                >
                  Decline
                </Button>
                <Button
                  variant="ghost"
                  onClick={() => {
                    setPicked([]);
                    setNote("");
                    firstChip.current?.focus();
                  }}
                >
                  Cancel
                </Button>
              </div>
            </>
          )}
        </Card>
      </Tray>
    </div>
  );
}
