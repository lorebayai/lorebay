import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Building2,
  ChevronLeft,
  House,
  Inbox,
  Layers,
  Newspaper,
  User,
} from "lucide-react";
import { expect, waitFor } from "storybook/test";
import { AppShell } from "../../../blocks/shell/app-shell";
import { Breadcrumb } from "../../../patterns/breadcrumb";
import { SettingsRow } from "../../../patterns/settings-row";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Field, FieldDescription, FieldLabel } from "../../../primitives/field";
import { Input } from "../../../primitives/input";
import { Tile } from "../../../primitives/tile";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { world } from "../../story-data/world";
import {
  SlugField,
  type SlugAvailability,
  type SlugFieldProps,
  type SlugSaveResult,
} from "./slug-field";
import { SlugInput } from "./slug-input";
import appShellStage from "../../../blocks/shell/app-shell/app-shell-stories.module.css";
import { cx } from "../../../styles/cx";
import styles from "./slug-field-stories.module.css";

const reserved = new Set(world.slugs.reserved);
const taken = new Set(world.slugs.taken);
const { name: longName, slug: longSlug } = world.worstCase.org;

function wait(ms: number) {
  return new Promise<void>((resolve) => setTimeout(resolve, ms));
}

async function check(slug: string): Promise<SlugAvailability> {
  await wait(250);
  if (reserved.has(slug)) return { status: "reserved" };
  if (taken.has(slug)) {
    const suggestions = [
      `${slug}-hq`,
      `${slug}-team`,
      slug.replace(/-/g, ""),
      `${slug}-2`,
      `${slug}-ops`,
    ].filter(
      (value) =>
        !reserved.has(value) && !taken.has(value) && value.length <= 63,
    );
    return { status: "taken", suggestions };
  }
  return { status: "free" };
}

const callbacks = {
  checkAvailability: check,
  onSave: async (): Promise<SlugSaveResult> => {
    await wait(600);
    return { status: "saved" };
  },
};

function Organization({
  worst = false,
  defaultDraft,
  ...props
}: Pick<SlugFieldProps, "defaultDraft" | "checkAvailability" | "onSave"> & {
  worst?: boolean;
}) {
  const orgName = worst ? longName : world.org.name;
  return (
    <section className={styles.desktop} aria-label="Organization settings">
      <Breadcrumb
        className={styles.breadcrumb}
        ancestors={[]}
        prefix="Rowanfield settings"
        current="Profile"
      />
      <Tray className={styles.tray} aria-label="Profile">
        <TrayHeader icon={Building2} heading={<h2>Profile</h2>} />
        <Card className={styles.desktopCard}>
          <p className={styles.description}>
            How Rowanfield shows in every link.
          </p>
          <SettingsRow
            label={<label htmlFor="org-name">Name</label>}
            value={
              <Input
                id="org-name"
                className={styles.name}
                defaultValue={orgName}
              />
            }
          />
          <SlugField
            prefix="lorebay.example.com/"
            {...props}
            defaultValue={worst ? longSlug : world.org.slug}
            defaultDraft={defaultDraft}
            label="Address"
            className={styles.address}
            addressOwner="Rowanfield"
            hint="Old links keep working, and nobody else can take the old address."
            renderLayout={({ inputId, field, save }) => (
              <>
                <SettingsRow
                  label={<label htmlFor={inputId}>Address</label>}
                  value={field}
                />
                <SettingsRow
                  label="Logo"
                  value={
                    <Tile
                      className={styles.orgTile}
                      size="sm"
                      tone="inverse"
                      letter="R"
                      label="Rowanfield"
                    />
                  }
                  action={<Button aria-label="Upload a logo">Upload</Button>}
                />
                <footer className={styles.footer}>
                  <span>Changes show to everyone in Rowanfield.</span>
                  {save}
                </footer>
              </>
            )}
          />
        </Card>
      </Tray>
    </section>
  );
}

const phoneTabs = [
  { id: "home", label: "Home", icon: House, href: "#home" },
  { id: "inbox", label: "Inbox", icon: Inbox, count: 3, href: "#inbox" },
  { id: "feed", label: "Feed", icon: Newspaper, href: "#feed" },
  { id: "spaces", label: "Spaces", icon: Layers, href: "#spaces" },
  { id: "me", label: "Me", icon: User, current: true, href: "#me" },
];

function Phone({ defaultDraft }: { defaultDraft?: string }) {
  return (
    <AppShell
      className={cx(appShellStage.stage, styles.phone)}
      areas={[]}
      phoneTabs={phoneTabs}
      breadcrumb={<span>Profile</span>}
      phoneIdentity={() => <h1 className={styles.phoneTitle}>Profile</h1>}
      search={() => null}
      back={
        <Button
          variant="ghost"
          leadingIcon={ChevronLeft}
          className={styles.back}
          render={<a href="#me" />}
        >
          Me
        </Button>
      }
    >
      <Tray aria-label="Profile">
        <TrayHeader icon={User} heading={<h2>Profile</h2>} />
        <Card className={styles.phoneCard}>
          <SlugField
            prefix="lorebay.example.com/"
            {...callbacks}
            variant="split"
            defaultValue={world.me.personal}
            defaultDraft={defaultDraft}
            label="Username"
            hint="Old links keep working, and nobody else can take the old username. Your tokens, webhooks, and agents keep working."
            renderLayout={({ inputId, field, save }) => (
              <>
                <label className={styles.handle} htmlFor={inputId}>
                  Username
                </label>
                {field}
                {save}
              </>
            )}
          />
        </Card>
      </Tray>
    </AppShell>
  );
}

const meta = {
  title: "Product/Account/SlugField",
  component: SlugField,
  parameters: { a11y: { test: "error" } },
  args: {
    ...callbacks,
    defaultValue: world.org.slug,
    label: "Address",
    prefix: "lorebay.example.com/",
    addressOwner: "Rowanfield",
    hint: "Old links keep working, and nobody else can take the old address.",
  },
} satisfies Meta<typeof SlugField>;
export default meta;

type Story = StoryObj<typeof meta>;

export const Free: Story = {
  render: () => <Organization {...callbacks} defaultDraft="rowanfield-ops" />,
};
export const Unchanged: Story = {
  render: () => <Organization {...callbacks} />,
};
export const Taken: Story = {
  render: () => <Organization {...callbacks} defaultDraft="rowanfield-co" />,
};
export const AddressStatus: Story = {
  render: (args) => (
    <SlugField
      {...args}
      defaultValue=""
      defaultDraft={world.org.slug}
      statusOutsideField
      renderLayout={({ field, status, save }) => (
        <section
          aria-label="Organization address"
          className={styles.addressStatus}
        >
          {status}
          <details>
            <summary>Address</summary>
            {field}
          </details>
          {save}
        </section>
      )}
    />
  ),
  play: async ({ canvas, userEvent }) => {
    await expect(await canvas.findByText(/is available/u)).toBeVisible();
    const input = canvas.getByLabelText(/Address/u, { selector: "input" });
    const address = canvas.getByText("Address", { selector: "summary" });
    await expect(input).not.toBeVisible();
    await userEvent.click(address);
    await expect(input).toBeVisible();
    await expect(input).toHaveValue(world.org.slug);
    const taken = "rowanfield-co";
    await userEvent.clear(input);
    await userEvent.type(input, taken);
    const suggestion = await canvas.findByRole("button", {
      name: `Use ${taken}-hq`,
    });
    await userEvent.click(address);
    await expect(input).not.toBeVisible();
    await userEvent.click(suggestion);
    await expect(input).toHaveValue(`${taken}-hq`);
    await expect(await canvas.findByText(/is available/u)).toBeVisible();
  },
};
export const Reserved: Story = {
  render: () => <Organization {...callbacks} defaultDraft="inbox" />,
};
export const Characters: Story = {
  render: () => (
    <Organization {...callbacks} defaultDraft="Rowanfield Customer research" />
  ),
};
export const Empty: Story = {
  render: () => <Organization {...callbacks} defaultDraft="" />,
};
export const OneCharacter: Story = {
  render: () => <Organization {...callbacks} defaultDraft="a" />,
};
export const SixtyThreeCharacters: Story = {
  render: () => (
    <Organization
      {...callbacks}
      defaultDraft={`${longSlug}-holdings-group-west`}
    />
  ),
};
export const TooLong: Story = {
  render: () => (
    <Organization
      {...callbacks}
      defaultDraft={`${longSlug}-holdings-group-western`}
    />
  ),
};
export const WorstCase: Story = {
  render: () => (
    <Organization {...callbacks} worst defaultDraft={`${longSlug}-group`} />
  ),
};
function untilAborted<T>(_slug: string, { signal }: { signal: AbortSignal }) {
  return new Promise<T>((_, reject) => {
    signal.addEventListener(
      "abort",
      () => {
        reject(new Error("Request cancelled"));
      },
      { once: true },
    );
  });
}

export const Checking: Story = {
  render: () => (
    <Organization
      {...callbacks}
      defaultDraft="rowanfield-ops"
      checkAvailability={untilAborted<SlugAvailability>}
    />
  ),
};
export const Saving: Story = {
  render: () => (
    <Organization
      {...callbacks}
      defaultDraft="rowanfield-ops"
      onSave={untilAborted<SlugSaveResult>}
    />
  ),
  play: async ({ canvas, userEvent }) => {
    const save = canvas.getByRole("button", { name: /^Save$/ });
    await waitFor(() =>
      expect(save).not.toHaveAttribute("aria-disabled", "true"),
    );
    await userEvent.click(save);
  },
};
export const Saved: Story = {
  render: () => <Organization {...callbacks} defaultDraft="rowanfield-ops" />,
  play: async ({ canvas, userEvent }) => {
    const save = canvas.getByRole("button", { name: /^Save$/ });
    await waitFor(() =>
      expect(save).not.toHaveAttribute("aria-disabled", "true"),
    );
    await userEvent.click(save);
    await canvas.findByText(
      (_, element) =>
        element?.getAttribute("role") === "status" &&
        /^Saved\. Rowanfield's address is /.test(element.textContent),
    );
  },
};
export const CheckFailed: Story = {
  render: () => (
    <Organization
      {...callbacks}
      defaultDraft="rowanfield-ops"
      checkAvailability={() => {
        throw new Error("Availability check failed");
      }}
    />
  ),
};
export const SaveFailed: Story = {
  render: () => (
    <Organization
      {...callbacks}
      defaultDraft="rowanfield-ops"
      onSave={() => {
        throw new Error("Address save failed");
      }}
    />
  ),
  play: async ({ canvas, userEvent }) => {
    const save = canvas.getByRole("button", { name: /^Save$/ });
    await waitFor(() =>
      expect(save).not.toHaveAttribute("aria-disabled", "true"),
    );
    await userEvent.click(save);
    await canvas.findByText(/Couldn't save this address/);
  },
};
export const OnAPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Phone />,
};
export const TakenOnAPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <Phone defaultDraft="elena-ortiz" />,
};

const usernameInput = (
  <Field name="username">
    <FieldLabel>Username</FieldLabel>
    <SlugInput prefix="lorebay.example.com/" defaultValue="elena-ortiz" />
    <FieldDescription>
      Use 1 to 63 lowercase letters, numbers or hyphens.
    </FieldDescription>
  </Field>
);
export const InAForm: Story = { render: () => usernameInput };
export const InAFormOnAPhone: Story = {
  ...InAForm,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const RightToLeft: Story = {
  ...Free,
  globals: { direction: "rtl" },
};
export const InAFormRightToLeft: Story = {
  globals: { direction: "rtl" },
  render: () => usernameInput,
};
export const RepairAddress: Story = {
  render: () => <Organization {...callbacks} defaultDraft="Großbäckerei" />,
  play: async ({ canvas }) => {
    const button = await canvas.findByRole("button", {
      name: /Use grossbackerei/u,
    });
    await expect(button).toBeVisible();
  },
};
