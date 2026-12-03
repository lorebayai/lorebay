import { Mail, UserRoundPlus } from "lucide-react";
import { useState, type ReactNode } from "react";
import { fireEvent, within } from "storybook/test";
import { Icon } from "../../icon";
import { Avatar, AvatarFallback } from "../avatar";
import { Button } from "../button";
import { Card } from "../card";
import { StateChip } from "../state-chip";
import { Tag } from "../tag";
import { Tile } from "../tile";
import { createToaster, ToastRegion } from "../toast";
import {
  Combobox,
  ComboboxActions,
  ComboboxChip,
  ComboboxChipRemove,
  ComboboxChips,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxGroup,
  ComboboxGroupLabel,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
  ComboboxTrigger,
  ComboboxValue,
  matchesComboboxQuery,
} from "./index";
import { StagedCombobox } from "./index";
import styles from "./combobox.stories.module.css";

export type PickerCandidate = {
  id: string;
  name: string;
  kind: "person" | "agent";
  invited?: boolean;
  harness?: string;
};

const longName = "Maximiliana Oyelaran-Featherstonehaugh";
const longInvite =
  "maria.fernanda.oliveira-castellanos+regional-operations@rowanfield.example";

const people = [
  { kind: "person", id: "dana", name: "Dana Brooks" },
  { kind: "person", id: "elena", name: "Elena Ortiz" },
  { kind: "person", id: "miles", name: "Miles Carter" },
  { kind: "person", id: "priya", name: "Priya Nair" },
  { kind: "person", id: "alex", name: "Alex Novak" },
  { kind: "person", id: "remy", name: "Remy Vale", invited: true },
] as const satisfies readonly PickerCandidate[];

const extraPeople = [
  { kind: "person", id: "sakura", name: "渡辺 さくら" },
  { kind: "person", id: "jo", name: "Jo Li" },
  { kind: "person", id: "noor", name: "Noor Haddad" },
  { kind: "person", id: "kofi", name: "Kofi Mensah" },
  { kind: "person", id: "ana", name: "Ana Reyes" },
] as const satisfies readonly PickerCandidate[];

export function ownerCandidates(worst = false) {
  if (!worst) return [...people];
  const [dana, elena, miles, priya, alex, remy] = people;
  const [sakura, jo, ...others] = extraPeople;
  return [
    { ...dana, name: longName },
    elena,
    sakura,
    jo,
    miles,
    priya,
    alex,
    ...others,
    { ...remy, name: longInvite },
  ];
}

export function opsCandidates(worst = false): PickerCandidate[] {
  const [dana, , , priya, alex] = people;
  const [sakura, , noor] = extraPeople;
  return [
    ...(worst
      ? [
          { ...dana, name: longName },
          sakura,
          alex,
          { ...noor, name: "Maria Fernanda Oliveira-Castellanos" },
        ]
      : [dana, priya, alex, noor]),
    { id: "scout", name: "Scout", kind: "agent", harness: "cursor" },
    { id: "quill", name: "Quill", kind: "agent", harness: "codex" },
    ...(worst
      ? [
          {
            id: "payables",
            name: "Payables Reconciler",
            kind: "agent" as const,
            harness: "claude-code",
          },
        ]
      : []),
  ];
}

type MarkProps = {
  candidate?: PickerCandidate;
  size: "trigger" | "owner" | "member" | "chip";
};

function Mark({ candidate, size }: MarkProps) {
  const initial = Array.from(candidate?.name ?? "")[0]?.toUpperCase();
  if (!candidate)
    return <span aria-hidden="true" className={styles.emptyMark} />;
  if (candidate.kind === "agent")
    return (
      <Tile
        letter={initial ?? ""}
        size="sm"
        className={styles.mark}
        data-mark-size={size}
      />
    );
  return (
    <Avatar
      aria-hidden="true"
      size={size === "member" ? "sm" : "xs"}
      variant={candidate.invited ? "hollow" : "default"}
      className={styles.mark}
      data-mark-size={size}
    >
      <AvatarFallback>{initial}</AvatarFallback>
    </Avatar>
  );
}

type PickerSlots = {
  row?: (candidate: PickerCandidate) => ReactNode;
};

export function OwnerExample({
  candidates = ownerCandidates(),
  phone = false,
  disabled = false,
  status = <StateChip tone="risk">At risk</StateChip>,
  row,
  goal = "Vendor payments",
  context = "Ops & support · due Dec 5",
  organization = "Rowanfield",
}: PickerSlots & {
  candidates?: PickerCandidate[];
  phone?: boolean;
  disabled?: boolean;
  status?: ReactNode;
  goal?: string;
  context?: string;
  organization?: string;
}) {
  const [owner, setOwner] = useState<PickerCandidate | undefined>(
    candidates[0],
  );
  const [query, setQuery] = useState("");
  const [button, setButton] = useState<HTMLButtonElement | null>(null);
  const typed = query.trim();
  const hits = candidates.filter(({ name }) =>
    matchesComboboxQuery(name, typed),
  );
  const invite = {
    id: "invite",
    name: typed.includes("@") ? typed : `${typed}@…`,
    kind: "person",
    invited: true,
  } as const;
  const ownerName = owner?.name ?? "No owner";
  const picker = (
    <Combobox
      filter={false}
      presentation={phone ? "sheet" : "popover"}
      value={owner?.id ?? "unassigned"}
      disabled={disabled}
      itemToLabel={(id) =>
        id === owner?.id
          ? ownerName
          : id === "unassigned"
            ? "No owner"
            : (candidates.find((candidate) => candidate.id === id)?.name ?? id)
      }
      onValueChange={(value, details) => {
        if (details.reason === "item-press") {
          setOwner(
            value === invite.id
              ? invite
              : candidates.find(({ id }) => id === value),
          );
        }
      }}
      query={query}
      onQueryChange={(next, details) => {
        if (details.reason === "input-change") setQuery(next);
      }}
      onOpenChange={(open) => {
        if (open) setQuery("");
      }}
    >
      <ComboboxTrigger
        variant={phone ? "row" : "field"}
        aria-description={owner?.invited ? "Invited" : undefined}
        ref={setButton}
      >
        <span className={styles.fieldKey}>{phone ? "Owner" : "Owner:"}</span>
        <span className={styles.fieldValue}>
          <Mark candidate={owner} size="trigger" />
          <span className={styles.ellipsis} title={owner?.name}>
            {ownerName}
          </span>
        </span>
      </ComboboxTrigger>
      <ComboboxContent
        anchor={button}
        aria-label="Owner"
        className={styles.ownerContent}
      >
        <ComboboxInput
          autoFocus
          aria-label="Owner"
          placeholder="Pick an owner…"
        />
        {!hits.length && (
          <p className={styles.noMatch}>No one in Finance named '{typed}'</p>
        )}
        <ComboboxList aria-label="People in Ops & support">
          {!typed && (
            <ComboboxItem
              value="unassigned"
              label="No owner"
              leading={<Mark size="owner" />}
            />
          )}
          {hits.length ? (
            <ComboboxGroup>
              <ComboboxGroupLabel>People in Ops & support</ComboboxGroupLabel>
              {hits.map((candidate) => (
                <ComboboxItem
                  key={candidate.id}
                  value={candidate.id}
                  label={candidate.name}
                  leading={
                    row ? undefined : (
                      <Mark size="owner" candidate={candidate} />
                    )
                  }
                  trailing={
                    !row && candidate.invited ? <Tag>Invited</Tag> : undefined
                  }
                >
                  {row?.(candidate)}
                </ComboboxItem>
              ))}
            </ComboboxGroup>
          ) : (
            <ComboboxItem
              value={invite.id}
              variant="action"
              label={`Invite ${invite.name} to ${organization}`}
              leading={<Icon icon={Mail} />}
            />
          )}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  );

  return phone ? (
    <div className={styles.phoneGoal}>
      <h1>{goal}</h1>
      <div className={styles.phoneMeta}>
        {status}
        <span>{context}</span>
      </div>
      <Card size="tight">{picker}</Card>
    </div>
  ) : (
    <Card size="tight" className={styles.goal}>
      <div className={styles.goalHeading}>
        <h1>{goal}</h1>
        {status}
      </div>
      <p className={styles.meta}>{context}</p>
      {picker}
    </Card>
  );
}

export function StagedExample({
  candidates = opsCandidates(),
  selection = ["dana", "scout"],
  row,
  space = "Customer research",
}: PickerSlots & {
  candidates?: PickerCandidate[];
  selection?: string[];
  space?: string;
}) {
  const [toaster] = useState(createToaster);
  const [added, setAdded] = useState<string[]>([]);
  const [initial, setInitial] = useState(selection);
  const [button, setButton] = useState<HTMLButtonElement | null>(null);
  const matches = candidates.filter(
    (candidate) => !added.includes(candidate.id),
  );
  const find = (id: string) =>
    candidates.find((candidate) => candidate.id === id);
  const action = `Add to ${space}`;
  const groups = [
    { kind: "person", label: "People" },
    { kind: "agent", label: "Agents" },
  ];

  return (
    <>
      <StagedCombobox
        presentation="popover"
        value={initial}
        itemToLabel={(value) => find(value)?.name ?? value}
        onOpenChange={(open) => {
          if (!open) setInitial([]);
        }}
        onApply={(values) => {
          setAdded((previous) => [...previous, ...values]);
          const names = values.map((id) => find(id)?.name ?? id);
          const summary =
            names.length > 2
              ? `${names[0] ?? ""} and ${String(names.length - 1)} more`
              : names.join(" and ");
          toaster.success(`Added ${summary} to ${space}`);
        }}
      >
        <ComboboxTrigger
          variant="button"
          ref={setButton}
          render={<Button leadingIcon={UserRoundPlus} />}
        >
          {action}
        </ComboboxTrigger>
        <ComboboxContent variant="multiple" anchor={button} aria-label={action}>
          <ComboboxChips aria-label="Selected people and agents">
            <ComboboxValue>
              {({ labels, value }) =>
                (value as string[]).map((id, index) => {
                  const label = labels[index] ?? id;
                  return (
                    <ComboboxChip key={id} value={id}>
                      <Mark candidate={find(id)} size="chip" />
                      <span className={styles.ellipsis} title={label}>
                        {label}
                      </span>
                      <ComboboxChipRemove aria-label={`Remove ${label}`} />
                    </ComboboxChip>
                  );
                })
              }
            </ComboboxValue>
            <ComboboxInput
              variant="plain"
              autoFocus
              aria-label="Find people or agents"
              placeholder="Find people or agents…"
            />
          </ComboboxChips>
          <ComboboxEmpty>
            {({ empty, query }) =>
              empty ? `No people or agents named '${query.trim()}'` : null
            }
          </ComboboxEmpty>
          <ComboboxList aria-label={`People and agents not in ${space}`}>
            {groups.map(({ kind, label }) => {
              const items = matches.filter(
                (candidate) => candidate.kind === kind,
              );
              return (
                items.length > 0 && (
                  <ComboboxGroup key={kind}>
                    <ComboboxGroupLabel>{label}</ComboboxGroupLabel>
                    {items.map((candidate) => (
                      <ComboboxItem
                        key={candidate.id}
                        value={candidate.id}
                        label={candidate.name}
                        variant="multiple"
                        leading={
                          row ? undefined : (
                            <Mark candidate={candidate} size="member" />
                          )
                        }
                      >
                        {row?.(candidate)}
                      </ComboboxItem>
                    ))}
                  </ComboboxGroup>
                )
              );
            })}
          </ComboboxList>
          <ComboboxActions />
        </ComboboxContent>
      </StagedCombobox>
      <ToastRegion toaster={toaster} />
    </>
  );
}

export const phoneGlobals = { viewport: { value: "phone", isRotated: false } };

export function openOwner({ canvasElement }: { canvasElement: HTMLElement }) {
  within(canvasElement)
    .getByRole("button", { name: /^Owner\b/ })
    .click();
}

export async function filterOwner(canvasElement: HTMLElement, text: string) {
  openOwner({ canvasElement });
  const input = await within(canvasElement).findByRole("combobox", {
    name: "Owner",
  });
  await fireEvent.change(input, { target: { value: text } });
}

export function openStaged({ canvasElement }: { canvasElement: HTMLElement }) {
  within(canvasElement)
    .getByRole("button", { name: "Add to Customer research" })
    .click();
}
