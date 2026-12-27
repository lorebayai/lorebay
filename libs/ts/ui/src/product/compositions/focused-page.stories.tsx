import { devicePairing } from "../story-data/work-examples";
import { world } from "../story-data/world";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { ArrowLeftRight, BookOpen, Layers, ShieldCheck } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { Logo } from "../../brand/logo";
import { Seal } from "../../brand/seal";
import { Icon } from "../../icon";
import {
  FocusedPage,
  FocusedPageFacts,
  FocusedPageLead,
} from "../../patterns/focused-page";
import styles from "../../patterns/focused-page/focused-page-stories.module.css";
import { Button } from "../../primitives/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "../../primitives/disclosure";
import { DialogFooter } from "../../primitives/dialog";
import { Link, type LinkProps } from "../../primitives/link";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectLabel,
  SelectTrigger,
} from "../../primitives/select";
import { cx } from "../../styles/cx";
import { Tile } from "../../primitives/tile";
import { HarnessLogo } from "../agents/harness-logo";
import { FactList } from "../shared/fact-list";
import { SheetBand } from "../shared/sheet-band";

const titles = {
  consent: "Claude Code wants to act for Elena Ortiz in Rowanfield",
  cli: "Sign the CLI in on this computer?",
  signed: "You're signed in",
};

type Page = keyof typeof titles;

type PreviewProps = {
  initialPage: Page;
  expanded?: boolean;
};

function DemoLink({ onClick, ...props }: LinkProps) {
  return (
    <Link
      {...props}
      href="#"
      onClick={(event) => {
        event.preventDefault();
        onClick?.(event);
      }}
    />
  );
}

function ConsentParties() {
  return (
    <div className={styles.parties}>
      <div className={styles.party}>
        <span className={styles.harnessTile}>
          <HarnessLogo
            harness="claude-code"
            namedBy={null}
            variant="brand"
            presentation="nested"
          />
        </span>
        <span>Claude Code</span>
      </div>
      <Icon icon={ArrowLeftRight} className={styles.arrow} />
      <div className={styles.party}>
        <Tile
          className={styles.partyTile}
          letter={world.org.initial}
          tone="inverse"
        />
        <span>{world.org.name}</span>
      </div>
    </div>
  );
}

function ConsentDetails({ expanded }: { expanded?: boolean }) {
  return (
    <>
      <FocusedPageLead variant="aside">
        Sign-in returns to this computer.
      </FocusedPageLead>
      <ul className={styles.permissions} role="list">
        <li>
          <Icon icon={ShieldCheck} />
          <span>Works only in {world.org.name}.</span>
        </li>
        <li>
          <Icon icon={Layers} />
          <span>
            Can work in the spaces it joins and pass on your answers, in your
            words.
          </span>
        </li>
        <li>
          <Icon icon={BookOpen} />
          <span>
            <DemoLink className={styles.terms}>
              Claude Code receives what it reads there, under Claude's terms ›
            </DemoLink>
          </span>
        </li>
      </ul>
      <Disclosure defaultOpen={expanded} className={styles.disclosure}>
        <DisclosureTrigger variant="row" className={styles.trigger}>
          What exactly
        </DisclosureTrigger>
        <DisclosurePanel className={styles.panel}>
          <FocusedPageFacts
            className={styles.facts}
            rows={[
              ["Works in", "Rowanfield only"],
              ["Posts", "only to you"],
              [
                "It can",
                "do work and propose edits, never approve its own work",
              ],
            ]}
          />
        </DisclosurePanel>
      </Disclosure>
      <p className={cx(styles.copy, styles.footnote)}>
        You can disconnect it any time on My agents.
      </p>
    </>
  );
}

function FocusedPagePreview({ initialPage, expanded }: PreviewProps) {
  const [page, setPage] = useState(initialPage);
  const heading = useRef<HTMLHeadingElement>(null);
  const previousPage = useRef(page);
  useLayoutEffect(() => {
    if (previousPage.current !== page) {
      heading.current?.focus();
      previousPage.current = page;
    }
  }, [page]);

  const cases = {
    consent: {
      trust: <ConsentParties />,
      children: <ConsentDetails expanded={expanded} />,
      secondaryAction: <Button size="lg">Cancel</Button>,
      primaryAction: (
        <Button
          variant="primary"
          size="lg"
          onClick={() => {
            setPage("signed");
          }}
        >
          Connect Claude Code
        </Button>
      ),
    },
    cli: {
      children: (
        <>
          <div className={styles.code}>
            <b>{devicePairing.code}</b>
            <span>Check that your terminal shows this code.</span>
          </div>
          <FocusedPageFacts
            className={styles.facts}
            rows={[
              ["Device", devicePairing.device],
              ["Asked", devicePairing.asked],
              ["Signed in as", devicePairing.account.email],
            ]}
          />
          <div className={styles.picker}>
            <Select defaultValue={world.org.slug}>
              <SelectLabel>Works in</SelectLabel>
              <SelectTrigger size="lg" />
              <SelectContent size="lg" sheetTitle="Works in">
                <SelectItem value={world.org.slug}>{world.org.name}</SelectItem>
                <SelectItem value="personal">Your personal account</SelectItem>
              </SelectContent>
            </Select>
          </div>
        </>
      ),
      secondaryAction: <Button size="lg">Cancel</Button>,
      primaryAction: (
        <Button
          variant="primary"
          size="lg"
          onClick={() => {
            setPage("signed");
          }}
        >
          Sign in the CLI
        </Button>
      ),
    },
    signed: {
      trust: <Seal pose="approved" size="moment" className={styles.seal} />,
      description: "Go back to your terminal. You can close this tab.",
    },
  };

  return (
    <div className={styles.composition}>
      <FocusedPage
        {...cases[page]}
        fullScreen
        brand={<Logo />}
        title={
          <h1 ref={heading} tabIndex={-1}>
            {titles[page]}
          </h1>
        }
        titleSize={
          page === "consent" || page === "cli" ? "section" : "headline"
        }
      />
    </div>
  );
}

function SheetPreview({ long }: { long?: boolean }) {
  const asker = world.agents[0]?.name ?? "Quill";
  const name = long ? world.worstCase.spaceName : "Refund caps";
  return (
    <FocusedPage
      fullScreen
      appearance="sheet"
      brand={<Logo />}
      back={
        <Button variant="ghost" size="page-action">
          Back to Inbox
        </Button>
      }
      trust={<p className={styles.copy}>{asker} asks · Crew launch · 20 h</p>}
      title={<h1>Change the {name} Rule</h1>}
      footer={`${asker} hears what you decide.`}
    >
      <SheetBand>
        <p>Agents read this Rule at session start.</p>
        <p>
          {long
            ? `Send every refund above the cap to ${world.worstCase.long.email} with the order number and the carrier’s confirmation.`
            : "Refunds above $200 need a lead’s approval."}
        </p>
      </SheetBand>
      <FactList
        variant="sheet"
        facts={[
          { label: "Goes in", value: "Policies" },
          {
            label: "Decides",
            value: long ? world.worstCase.long.name : world.me.name,
          },
        ]}
      />
      <Disclosure>
        <DisclosureTrigger variant="row">Details</DisclosureTrigger>
        <DisclosurePanel>Opened from the command line</DisclosurePanel>
      </Disclosure>
      <DialogFooter data-ends-as-dialog="">
        <Button variant="secondary" size="page-action">
          Decline…
        </Button>
        <Button variant="primary" size="page-action">
          Continue to approval
        </Button>
      </DialogFooter>
    </FocusedPage>
  );
}

const meta = {
  title: "Product/Compositions/FocusedPage",
  component: FocusedPagePreview,
  parameters: { layout: "fullscreen" },
  args: { initialPage: "consent" },
  render: (args) => <FocusedPagePreview key={args.initialPage} {...args} />,
} satisfies Meta<typeof FocusedPagePreview>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Consent: Story = {};
export const ConsentExpanded: Story = { args: { expanded: true } };
export const CliSignIn: Story = { args: { initialPage: "cli" } };
export const SignedIn: Story = { args: { initialPage: "signed" } };
export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Sheet: Story = {
  tags: ["rtl"],
  render: () => <SheetPreview />,
};
export const SheetPhone: Story = {
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <SheetPreview />,
};
export const SheetLongText: Story = {
  tags: ["rtl"],
  render: () => <SheetPreview long />,
};
export const SheetLongTextPhone: Story = {
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <SheetPreview long />,
};
