import { foldLetters } from "../../format/search-text";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { Wrench } from "lucide-react";
import { useState } from "react";
import { fireEvent, userEvent, within } from "storybook/test";
import { Card } from "../card";
import { Tile } from "../tile";
import {
  NativeSelect,
  Select,
  SelectContent,
  SelectEmpty,
  SelectGroup,
  SelectGroupLabel,
  SelectInput,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectTrigger,
  type ListFilter,
  type SelectProps,
} from "./index";
import {
  ApprovalSelect,
  longSpace,
  openApprovalSelect,
  phoneGlobals,
} from "./select.examples";
import styles from "./select.stories.module.css";

const meta = {
  title: "Primitives/Select",
  component: Select<string>,
  tags: ["autodocs"],
  parameters: { layout: "padded" },
  decorators: [
    (Story) => (
      <main>
        <Story />
      </main>
    ),
  ],
} satisfies Meta<typeof Select<string>>;

export default meta;
type Story = StoryObj<SelectProps>;

const timeZones = [
  {
    label: "Americas",
    normal: [
      ["America/Los_Angeles", "America – Los Angeles (PT)", "−8"],
      ["America/Denver", "America – Denver (MT)", "−7"],
      ["America/Chicago", "America – Chicago (CT)", "−6"],
      ["America/New_York", "America – New York (ET)", "−5"],
      ["America/Toronto", "America – Toronto (ET)", "−5"],
      ["America/Sao_Paulo", "America – São Paulo (BRT)", "−3"],
    ],
    extra: [
      [
        "America/Argentina/ComodRivadavia",
        "America – Argentina – Comodoro Rivadavia (ART)",
        "−3",
      ],
      [
        "America/North_Dakota/New_Salem",
        "America – North Dakota – New Salem (CT)",
        "−6",
      ],
      [
        "America/Indiana/Petersburg",
        "America – Indiana – Petersburg (ET)",
        "−5",
      ],
    ],
  },
  {
    label: "Europe",
    normal: [
      ["Europe/London", "Europe – London (GMT)", "+0"],
      ["Europe/Lisbon", "Europe – Lisbon (WET)", "+0"],
      ["Europe/Paris", "Europe – Paris (CET)", "+1"],
      ["Europe/Berlin", "Europe – Berlin (CET)", "+1"],
      ["Europe/Athens", "Europe – Athens (EET)", "+2"],
    ],
    extra: [],
  },
  {
    label: "Asia and Pacific",
    normal: [
      ["Asia/Kolkata", "Asia – Kolkata (IST)", "+5:30"],
      ["Asia/Singapore", "Asia – Singapore (SGT)", "+8"],
      ["Asia/Tokyo", "Asia – Tokyo (JST)", "+9"],
      ["Australia/Sydney", "Australia – Sydney (AET)", "+11"],
      ["Pacific/Auckland", "Pacific – Auckland (NZT)", "+13"],
    ],
    extra: [
      ["Asia/Ho_Chi_Minh", "Asia – Ho Chi Minh (ICT)", "+7"],
      [
        "Antarctica/DumontDUrville",
        "Antarctica – Dumont d'Urville (DDUT)",
        "+10",
      ],
      ["Pacific/Chatham", "Pacific – Chatham (CHAST)", "+13:45"],
    ],
  },
] as const;

function foldSearch(value: string) {
  return foldLetters(value).replaceAll("−", "-");
}

function TimeZoneSelect({ worst = false }: { worst?: boolean }) {
  const [query, setQuery] = useState("");
  const groups = timeZones.map(({ label, normal, extra }) => ({
    label,
    items: [...normal, ...(worst ? extra : [])].map(
      ([value, label, offset]) => ({
        value,
        label,
        hint: `UTC${offset}`,
      }),
    ),
  }));
  const options = new Map<string, { label: string; hint: string }>(
    groups.flatMap(({ items }) =>
      items.map((item) => [item.value, item] as const),
    ),
  );
  const filterTimeZone: ListFilter = (item, query) =>
    foldSearch(`${item.label} ${options.get(item.value)?.hint ?? ""}`).includes(
      foldSearch(query.trim()),
    );
  return (
    <form className={styles.timeZoneStage}>
      <Card size="tight" className={styles.field}>
        <Select
          name="timeZone"
          presentation="popover"
          itemToLabel={(value) => options.get(value)?.label ?? value}
          defaultValue={
            worst ? "America/Argentina/ComodRivadavia" : "America/Los_Angeles"
          }
          onQueryChange={setQuery}
          filter={filterTimeZone}
        >
          <SelectLabel>Time zone</SelectLabel>
          <SelectTrigger />
          <SelectContent variant="search">
            <SelectInput
              aria-label="Find a time zone"
              placeholder="Find a time zone…"
            />
            <SelectList aria-label="Time zone">
              {groups.map((group) => (
                <SelectGroup key={group.label}>
                  <SelectGroupLabel>{group.label}</SelectGroupLabel>
                  {group.items.map(({ hint, ...option }) => (
                    <SelectItem
                      key={option.value}
                      {...option}
                      hint={hint}
                      aria-label={`${option.label}, ${hint}`}
                    />
                  ))}
                </SelectGroup>
              ))}
            </SelectList>
            <SelectEmpty>{`No time zone matches '${query.trim()}'`}</SelectEmpty>
          </SelectContent>
        </Select>
      </Card>
    </form>
  );
}

function openTimeZone(query = "") {
  return async ({ canvasElement }: { canvasElement: HTMLElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(canvas.getByRole("combobox", { name: "Time zone" }));
    if (query) {
      const input = await canvas.findByRole("combobox", {
        name: "Find a time zone",
      });
      await fireEvent.input(input, { target: { value: query } });
    }
  };
}

function ApprovalStage({
  worst = false,
  open = true,
  disabled = false,
}: {
  worst?: boolean;
  open?: boolean;
  disabled?: boolean;
}) {
  const space = worst ? longSpace : "Customer research";
  return (
    <form className={styles.stage}>
      <div className={open ? styles.approval : undefined}>
        <Card size="tight" className={styles.field}>
          <ApprovalSelect
            space={space}
            worst={worst}
            open={open && !worst}
            disabled={disabled}
          />
        </Card>
      </div>
      <Card size="tight" className={styles.field}>
        <p className={styles.fieldLabel}>Space</p>
        <p className={styles.plain}>
          <Tile icon={Wrench} size="sm" className={styles.tile} />
          <span>{space}</span>
        </p>
      </Card>
    </form>
  );
}

export const Approval: Story = { render: () => <ApprovalStage /> };
export const ApprovalWorst: Story = {
  render: () => <ApprovalStage worst />,
  play: openApprovalSelect,
};
export const Closed: Story = { render: () => <ApprovalStage open={false} /> };
export const Disabled: Story = {
  render: () => <ApprovalStage disabled open={false} />,
};
export const TimeZone: Story = {
  render: () => <TimeZoneSelect />,
  play: openTimeZone(),
};
export const TimeZoneClosed: Story = { render: () => <TimeZoneSelect /> };
export const TimeZoneFiltered: Story = {
  render: () => <TimeZoneSelect />,
  play: openTimeZone("eur"),
};
export const TimeZoneNoMatch: Story = {
  render: () => <TimeZoneSelect />,
  play: openTimeZone("zz"),
};
export const TimeZoneWorst: Story = {
  render: () => <TimeZoneSelect worst />,
  play: openTimeZone(),
};
export const OpenOnPhone: Story = {
  globals: phoneGlobals,
  play: openApprovalSelect,
  render: () => (
    <div className={styles.stage}>
      <Card size="tight">
        <ApprovalSelect phone />
      </Card>
    </div>
  ),
};

export const WrappingValueOnPhone: Story = {
  globals: phoneGlobals,
  render: () => {
    const choice =
      "Member · Works in every space they're added to, with that space's role";
    return (
      <Select defaultValue={choice} presentation="sheet">
        <SelectTrigger aria-label="Role" wrap />
        <SelectContent sheetTitle="Role">
          <SelectList>
            <SelectItem value={choice}>{choice}</SelectItem>
            <SelectItem value="Admin">Admin</SelectItem>
          </SelectList>
        </SelectContent>
      </Select>
    );
  },
};

const withoutScript = (
  <NativeSelect aria-label="Namespace" defaultValue="">
    <option value="" disabled>
      Choose a namespace
    </option>
    <option value="rowanfield">Rowanfield</option>
    <option value="pinecrest">Pinecrest</option>
  </NativeSelect>
);
export const WithoutScript: Story = { render: () => withoutScript };
export const WithoutScriptRightToLeft: Story = {
  globals: { direction: "rtl" },
  render: () => withoutScript,
};

const editions = [
  { value: "current", label: "Current edition" },
  {
    value: "expanded",
    label: "Expanded edition with 1,240 pages and illustrations",
  },
];

function TitleChoice({
  open = false,
  long = false,
  disabled = false,
}: {
  open?: boolean;
  long?: boolean;
  disabled?: boolean;
}) {
  return (
    <h1 className={styles.sentenceTitle}>
      Read the{" "}
      <Select
        defaultValue={long ? "expanded" : "current"}
        defaultOpen={open}
        disabled={disabled}
        items={editions}
      >
        <SelectTrigger variant="title" aria-label="Edition" />
        <SelectContent wrap sheetTitle="Edition">
          <SelectList>
            {editions.map((edition) => (
              <SelectItem key={edition.value} {...edition} />
            ))}
          </SelectList>
        </SelectContent>
      </Select>
    </h1>
  );
}

export const SentenceChoice: Story = {
  tags: ["rtl"],
  render: () => <TitleChoice />,
};
export const SentenceChoiceLong: Story = {
  ...SentenceChoice,
  render: () => <TitleChoice long />,
  globals: phoneGlobals,
};
export const SentenceChoiceOpen: Story = {
  ...SentenceChoice,
  render: () => <TitleChoice open />,
};
export const SentenceChoiceDisabled: Story = {
  ...SentenceChoice,
  render: () => <TitleChoice disabled />,
};
