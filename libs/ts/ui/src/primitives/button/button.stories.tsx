"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { createTooltipController } from "@ui-sdk/react/tooltip";
import {
  Archive,
  ArrowRight,
  Check,
  ChevronRight,
  Circle,
  Mail,
  Save,
  Target,
  UserPlus,
} from "lucide-react";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type PointerEvent,
  type ReactNode,
  type SubmitEvent,
} from "react";
import { Icon } from "../../icon";
import { cx } from "../../styles/cx";
import {
  AlertDialog,
  AlertDialogClose,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogHeader,
  AlertDialogTitle,
} from "../alert-dialog";
import { Card } from "../card";
import { DialogFooter } from "../dialog";
import { Field, FieldLabel } from "../field";
import { GoalActionsStory } from "../icon-button/goal-actions-story";
import { IconButton } from "../icon-button";
import { Input } from "../input";
import { StateChip } from "../state-chip";
import { Tooltip, TooltipContent, TooltipTrigger } from "../tooltip";
import { VisuallyHidden } from "../visually-hidden";
import { Button } from "./button";
import { PhoneRequestStory } from "./phone-request-story";
import styles from "./button-stories.module.css";

const meta = {
  title: "Primitives/Button",
  component: Button,
  tags: ["autodocs"],
  args: { children: "Approve" },
} satisfies Meta<typeof Button>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ReasonInALine: Story = {
  parameters: { layout: "fullscreen" },
  render: () => <ReasonExample />,
};

export const TheSet: Story = {
  parameters: { layout: "fullscreen" },
  render: () => (
    <div className={styles.canvas}>
      <div className={styles.specimen}>
        <div className={styles.set}>
          <div className={styles.setMain}>
            <Card className={styles.setSheet}>
              <div className={styles.stack}>
                <p className={styles.caption}>Kinds</p>
                <div className={styles.row}>
                  <Button variant="primary">Approve</Button>
                  <Button>Decline</Button>
                  <Button variant="ghost">Skip</Button>
                </div>
              </div>
              <div className={styles.stack}>
                <p className={styles.caption}>Sizes</p>
                <div className={styles.sizes}>
                  <div>
                    <Button size="sm">Decline</Button>
                    <small>sm · 28</small>
                  </div>
                  <div>
                    <Button>Decline</Button>
                    <small>md · 36</small>
                  </div>
                  <div>
                    <Button size="lg">Decline</Button>
                    <small>lg · 40</small>
                  </div>
                </div>
              </div>
              <div className={styles.stack}>
                <p className={styles.caption}>Icon buttons, named by a tip</p>
                <GoalActionsStory />
              </div>
              <div className={styles.stack}>
                <p className={styles.caption}>With an icon</p>
                <div className={styles.row}>
                  <Button leadingIcon={UserPlus}>Add people</Button>
                </div>
              </div>
              <div className={styles.loadingDemo}>
                <p className={styles.caption}>
                  Loading keeps the width; the spinner waits 400ms. Try Approve.
                </p>
                <div className={styles.loadingRow}>
                  <ApprovalExample />
                  <ol className={styles.frames} inert aria-hidden="true">
                    <li>
                      <Button variant="primary" successLabel="Approved">
                        Approve
                      </Button>
                      <small>Click</small>
                    </li>
                    <li className={styles.frameArrow}>
                      <Icon icon={ChevronRight} />
                    </li>
                    <li>
                      <Button variant="primary" successLabel="Approved" loading>
                        Approve
                      </Button>
                      <small>After 400ms</small>
                    </li>
                    <li className={styles.frameArrow}>
                      <Icon icon={ChevronRight} />
                    </li>
                    <li>
                      <Button
                        variant="primary"
                        successLabel="Approved"
                        successful
                      >
                        Approve
                      </Button>
                      <small>Done, 1.5 s</small>
                    </li>
                  </ol>
                </div>
              </div>
            </Card>
            <DangerExample />
          </div>
          <div className={styles.phoneAside}>
            <p className={styles.caption}>
              On a phone: 44px, stacked full width
            </p>
            <PhoneRequestStory />
          </div>
        </div>
      </div>
    </div>
  ),
};

export const LabelSaysWhatsMissing: Story = {
  parameters: { layout: "fullscreen" },
  render: () => <EmailChangeExample />,
};

export const ReasonOnHoverFocusAndTap: Story = {
  parameters: { layout: "fullscreen" },
  render: () => <ArchiveReasonsExample />,
};

function ArchiveReasonsExample() {
  const [tooltip] = useState(createTooltipController);
  const preview = useRef(true);

  function endPreview(event: PointerEvent) {
    if (!preview.current || event.pointerType !== "mouse") return;
    preview.current = false;
    tooltip.close();
  }

  return (
    <StoryTray
      title="Goals"
      icon={Target}
      className={styles.goals}
      onPointerEnter={endPreview}
    >
      <GoalExample
        title="Vendor payments"
        owner="Ops & support · Dana Brooks"
        status="At risk"
        passed={2}
        total={5}
        unavailableReason="Only Dana, its owner, can archive it."
        tooltipController={tooltip}
      />
      <GoalExample
        title="Crew launch"
        owner="Customer research · Elena Ortiz"
        status="Off track"
        passed={1}
        unverified={1}
        total={4}
      />
    </StoryTray>
  );
}

export const OnPhone: Story = {
  render: () => (
    <div className={styles.canvas}>
      <div className={styles.specimen}>
        <div className={styles.stage}>
          <div className={styles.phoneAside}>
            <p className={styles.caption}>
              On a phone: 44px, stacked full width
            </p>
            <PhoneRequestStory />
          </div>
        </div>
      </div>
    </div>
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
};

export const Primary: Story = { args: { variant: "primary" } };
export const Secondary: Story = { args: { children: "Decline" } };
export const Ghost: Story = { args: { variant: "ghost", children: "Skip" } };
export const Danger: Story = { render: () => <DangerExample dialog /> };
export const WithIcon: Story = {
  args: { leadingIcon: UserPlus, children: "Add people" },
};
export const TrailingIcon: Story = {
  args: { trailingIcon: ArrowRight, children: "Open Vendor payments" },
};
export const Loading: Story = {
  args: { variant: "primary", loading: true, successLabel: "Approved" },
};
export const Success: Story = {
  args: { variant: "primary", successful: true, successLabel: "Approved" },
};
export const Disabled: Story = { args: { disabled: true } };
export const AsLink: Story = {
  args: { render: <a href="#checklist" />, children: "Deploy checklist" },
};
export const LongLabel: Story = {
  args: {
    variant: "primary",
    leadingIcon: Check,
    size: "touch",
    children:
      "Approve this payment batch for Müller GmbH with reference Rechnungskorrekturbuchungsnummer4821",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Sizes: Story = {
  args: { children: "Decline" },
  render: (args) => (
    <div className={styles.row}>
      <Button {...args} size="sm" />
      <Button {...args} size="md" />
      <Button {...args} size="lg" />
      <Button {...args} size="touch" />
    </div>
  ),
};

export const AsyncPress: Story = {
  args: { variant: "primary", leadingIcon: Save, children: "Save changes" },
  render: (args) => (
    <Button
      {...args}
      onClick={() =>
        new Promise<void>((resolve) => window.setTimeout(resolve, 1200))
      }
    />
  ),
};

function ReasonExample() {
  const hint = useId();
  return (
    <StoryTray title="Vendor payments" icon={Target}>
      <p className={styles.check}>
        <Icon icon={Circle} className={styles.pip} />
        <span>Payment batch approved</span>
        <small>C-4</small>
      </p>
      <div className={styles.reason}>
        <Button variant="primary" disabled aria-describedby={hint}>
          Approve
        </Button>
        <p id={hint}>Dana approves payments over $1,000.</p>
      </div>
    </StoryTray>
  );
}

function StoryTray({
  title,
  icon,
  children,
  className,
  onPointerEnter,
}: {
  title: string;
  icon: typeof Target;
  children: ReactNode;
  className?: string;
  onPointerEnter?: (event: PointerEvent) => void;
}) {
  return (
    <div className={styles.canvas}>
      <div className={styles.specimen}>
        <div className={styles.stage} onPointerEnter={onPointerEnter}>
          <section className={styles.tray}>
            <h2 className={styles.trayTitle}>
              <Icon icon={icon} />
              {title}
            </h2>
            <Card className={cx(styles.sheet, className)}>{children}</Card>
          </section>
        </div>
      </div>
    </div>
  );
}

function useActionFeedback() {
  const [phase, setPhase] = useState<"idle" | "loading" | "success">("idle");
  const [announcement, setAnnouncement] = useState("");
  const timer = useRef<number | undefined>(undefined);

  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
    },
    [],
  );

  function start(message: string, reset?: () => void) {
    if (timer.current !== undefined) return;
    setPhase("loading");
    timer.current = window.setTimeout(() => {
      setPhase("success");
      setAnnouncement(message);
      timer.current = window.setTimeout(() => {
        timer.current = undefined;
        setPhase("idle");
        setAnnouncement("");
        reset?.();
      }, 1500);
    }, 1200);
  }

  return { phase, announcement, start };
}

function ApprovalExample() {
  const { phase, announcement, start } = useActionFeedback();
  return (
    <div className={styles.row}>
      <Button
        variant="primary"
        loading={phase === "loading"}
        successful={phase === "success"}
        successLabel="Approved"
        onClick={() => {
          start("Approved");
        }}
      >
        Approve
      </Button>
      <Button>Decline</Button>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </div>
  );
}

function EmailChangeExample() {
  const [email, setEmail] = useState("");
  const { phase, announcement, start } = useActionFeedback();
  const address = email.trim();
  const valid = /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/.test(address);

  function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (valid)
      start(`Confirmation link sent to ${address}`, () => {
        setEmail("");
      });
  }

  return (
    <StoryTray title="Change email address" icon={Mail}>
      <form className={styles.form} noValidate onSubmit={submit}>
        <Field className={styles.emailField}>
          <FieldLabel className={styles.emailLabel}>
            New email address
          </FieldLabel>
          <Input
            className={styles.email}
            type="email"
            name="email"
            autoComplete="off"
            spellCheck={false}
            placeholder="name@rowanfield.example"
            value={email}
            onChange={(event) => {
              setEmail(event.currentTarget.value);
            }}
          />
        </Field>
        <div className={styles.row}>
          <Button
            type="submit"
            variant="primary"
            disabled={!valid}
            loading={phase === "loading"}
            successful={phase === "success"}
            successLabel="Sent"
          >
            {valid ? "Send confirmation link" : "Add an email first"}
          </Button>
        </div>
        <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      </form>
    </StoryTray>
  );
}

function GoalExample({
  title,
  owner,
  status,
  passed,
  total,
  unverified = 0,
  unavailableReason,
  tooltipController,
}: {
  title: string;
  owner: string;
  status: "At risk" | "Off track";
  passed: number;
  total: number;
  unverified?: number;
  unavailableReason?: string;
  tooltipController?: ReturnType<typeof createTooltipController>;
}) {
  return (
    <div className={styles.goal}>
      <p className={styles.goalName}>
        {title}
        <small>{owner}</small>
      </p>
      <div className={styles.goalActions}>
        <StateChip tone={status === "At risk" ? "risk" : "off"}>
          {status}
        </StateChip>
        <Tooltip
          defaultOpen={Boolean(unavailableReason)}
          toggleable={Boolean(unavailableReason)}
          controller={tooltipController}
          onOpenChange={(open, details) => {
            if (
              !open &&
              details.reason === "trigger-press" &&
              unavailableReason
            )
              details.cancel();
          }}
        >
          <TooltipTrigger
            render={
              <IconButton
                icon={Archive}
                label={`Archive ${title}`}
                size="sm"
                aria-disabled={unavailableReason ? true : undefined}
              />
            }
          />
          <TooltipContent
            sideOffset={6}
            align={unavailableReason ? "end" : "center"}
            alignOffset={unavailableReason ? -34 : 0}
            collisionPadding={unavailableReason ? 35 : undefined}
          >
            {unavailableReason ?? "Archive"}
          </TooltipContent>
        </Tooltip>
      </div>
      <div className={styles.checks}>
        <div className={styles.meter} aria-hidden="true">
          <span style={{ width: `${String((passed / total) * 100)}%` }} />
          {unverified > 0 ? (
            <span style={{ width: `${String((unverified / total) * 100)}%` }} />
          ) : null}
        </div>
        <small>
          {passed} of {total}
        </small>
      </div>
    </div>
  );
}

function DangerExample({ dialog = false }: { dialog?: boolean }) {
  const title = useId();
  const description = "Its 4 checks go with it.";
  if (dialog) {
    return (
      <AlertDialog defaultOpen>
        <AlertDialogContent
          className={styles.confirmation}
          initialFocus="[data-alert-story-cancel]"
        >
          <AlertDialogHeader>
            <AlertDialogTitle className={styles.confirmationTitle}>
              Delete Crew launch?
            </AlertDialogTitle>
            <AlertDialogDescription className={styles.confirmationDescription}>
              {description}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <DialogFooter className={styles.confirmationActions}>
            <AlertDialogClose data-alert-story-cancel="" render={<Button />}>
              Cancel
            </AlertDialogClose>
            <AlertDialogClose render={<Button variant="danger" />}>
              Delete goal
            </AlertDialogClose>
          </DialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    );
  }
  return (
    <div className={styles.stack}>
      <p className={styles.caption}>
        Danger: only inside the dialog that confirms it
      </p>
      <Card
        className={styles.confirmation}
        role="group"
        aria-labelledby={title}
      >
        <p id={title} className={styles.confirmationTitle}>
          Delete Crew launch?
        </p>
        <p className={styles.confirmationDescription}>{description}</p>
        <div className={styles.confirmationActions}>
          <Button>Cancel</Button>
          <Button variant="danger">Delete goal</Button>
        </div>
      </Card>
    </div>
  );
}

export const PageAction: Story = {
  args: { size: "page-action", variant: "primary", children: "Publish page" },
};

export const PageActionLongOnPhone: Story = {
  args: {
    size: "page-action",
    variant: "ghost",
    children: "Опубликовать страницу и уведомить участников",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CompactTouch: Story = {
  args: {
    size: "touch",
    density: "compact",
    variant: "ghost",
    children: "Return to the goal",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Answer: Story = {
  args: { variant: "primary", size: "answer" },
  tags: ["rtl"],
};

export const BlockedAnswer: Story = {
  args: {
    variant: "danger",
    size: "answer",
    disabled: true,
    focusableWhenDisabled: true,
    children: "Type your email first",
  },
  tags: ["rtl"],
};
