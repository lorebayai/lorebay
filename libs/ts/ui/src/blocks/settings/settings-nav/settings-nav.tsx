"use client";

import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  Bell,
  Bot,
  ChevronRight,
  Code,
  KeyRound,
  List,
  ShieldCheck,
  SquareTerminal,
  SunMoon,
  UserRound,
  Users,
  Webhook,
  type LucideIcon,
} from "lucide-react";
import { useId, useRef, type ReactNode } from "react";
import { Icon } from "../../../icon";
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from "../../../primitives/tooltip";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./settings-nav.module.css";

export type SettingsNavAccount =
  | { kind: "person"; name: string; initial: string; photo?: string }
  | { kind: "namespace"; name: string; initial: string; caption: string };

export type SettingsNavSection =
  | "profile"
  | "sign-in-and-security"
  | "notifications"
  | "appearance"
  | "tokens"
  | "webhooks"
  | "members"
  | "audit-log"
  | "agents";

export type SettingsNavEntry = { id: string; label: string; icon: LucideIcon };

export type SettingsNavExternal = "api-reference" | "plugin-commands";

export type SettingsNavProps = Omit<
  PartProps<"nav">,
  "children" | "onSelect"
> & {
  account: SettingsNavAccount;
  /** Released sections, and for a namespace the readable ones; drawn in Core's order. */
  sections: readonly SettingsNavSection[];
  /** The `settingsNavItems` fill, drawn before the Developer group. */
  entries?: readonly SettingsNavEntry[];
  /** Released Developer links. */
  externals?: readonly SettingsNavExternal[];
  current?: string;
  onSelect: (id: string) => void;
  onOpenExternal: (destination: SettingsNavExternal) => void;
  /** Use noninteractive content inside the Webhooks navigation button. */
  webhooksTag?: ReactNode;
};

type Section = SettingsNavEntry & { id: SettingsNavSection };

/** A namespace's Core sections, in the order every list of them keeps. */
export const namespaceSettingsSections = [
  { id: "members", label: "Members", icon: Users },
  { id: "audit-log", label: "Audit log", icon: List },
  { id: "agents", label: "Agents", icon: Bot },
] as const satisfies readonly Section[];

const accountSections = {
  person: [
    { id: "profile", label: "Profile", icon: UserRound },
    {
      id: "sign-in-and-security",
      label: "Sign-in & security",
      icon: ShieldCheck,
    },
    { id: "notifications", label: "Notifications", icon: Bell },
    { id: "appearance", label: "Appearance", icon: SunMoon },
  ],
  namespace: namespaceSettingsSections,
} satisfies Record<SettingsNavAccount["kind"], readonly Section[]>;

const developerSections: readonly Section[] = [
  { id: "tokens", label: "Tokens", icon: KeyRound },
  { id: "webhooks", label: "Webhooks", icon: Webhook },
];

const externalItems: readonly {
  id: SettingsNavExternal;
  label: string;
  icon: LucideIcon;
}[] = [
  { id: "api-reference", label: "API reference", icon: Code },
  { id: "plugin-commands", label: "Plugin commands", icon: SquareTerminal },
];

export function SettingsNav({
  account,
  sections,
  entries = [],
  externals = [],
  current,
  onSelect,
  onOpenExternal,
  webhooksTag,
  render,
  className,
  ...props
}: SettingsNavProps) {
  const titleId = useId();
  const developerId = useId();
  const labels = useRef(new Map<string, HTMLSpanElement>());

  const isPerson = account.kind === "person";
  const visibleSections = accountSections[account.kind].filter(({ id }) =>
    sections.includes(id),
  );
  const visibleDeveloperSections = developerSections.filter(({ id }) =>
    sections.includes(id),
  );
  const visibleExternals = externalItems.filter(({ id }) =>
    externals.includes(id),
  );
  const showDeveloper =
    isPerson &&
    (visibleDeveloperSections.length > 0 || visibleExternals.length > 0);

  if (visibleSections.length === 0 && entries.length === 0 && !showDeveloper) {
    return null;
  }

  function renderEntry({ id, label, icon }: SettingsNavEntry, tag?: ReactNode) {
    return (
      <li key={id}>
        <Tooltip
          onOpenChange={(open, details) => {
            const label = labels.current.get(id);
            if (open && (!label || label.scrollWidth <= label.clientWidth))
              details.cancel();
          }}
        >
          <TooltipTrigger
            render={<button type="button" />}
            aria-current={current === id ? "page" : undefined}
            className={styles.item}
            onClick={() => {
              onSelect(id);
            }}
          >
            <Icon icon={icon} className={styles.leadingIcon} />
            <span
              className={styles.label}
              ref={(node) => {
                if (node) labels.current.set(id, node);
                else labels.current.delete(id);
              }}
            >
              {label}
            </span>
            {tag != null && <span className={styles.trailing}>{tag}</span>}
          </TooltipTrigger>
          <TooltipContent>{label}</TooltipContent>
        </Tooltip>
      </li>
    );
  }

  return renderElement(
    "nav",
    mergeProps(
      {
        "aria-labelledby": titleId,
        className: partClassName(styles.nav, className),
        children: (
          <>
            <div className={styles.header}>
              <h2 className={styles.title} id={titleId}>
                {isPerson ? (
                  "Settings"
                ) : (
                  <>
                    <span className={styles.scope}>{account.name}</span>
                    <span> settings</span>
                  </>
                )}
              </h2>
            </div>
            {(visibleSections.length > 0 || entries.length > 0) && (
              <ul className={styles.list} role="list">
                {visibleSections.map((section) => renderEntry(section))}
                {entries.map((entry) => renderEntry(entry))}
              </ul>
            )}
            {showDeveloper && (
              <div>
                <p className={styles.caption} id={developerId}>
                  Developer
                </p>
                <ul
                  aria-labelledby={developerId}
                  className={styles.list}
                  role="list"
                >
                  {visibleDeveloperSections.map((section) =>
                    renderEntry(
                      section,
                      section.id === "webhooks" ? webhooksTag : undefined,
                    ),
                  )}
                  {visibleExternals.map(({ id, label, icon }) => (
                    <li key={id}>
                      <button
                        type="button"
                        className={styles.item}
                        onClick={() => {
                          onOpenExternal(id);
                        }}
                      >
                        <Icon icon={icon} className={styles.leadingIcon} />
                        <span className={styles.label}>{label}</span>
                        <Icon
                          icon={ChevronRight}
                          className={styles.externalIcon}
                        />
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </>
        ),
      },
      props,
    ),
    render,
  );
}
