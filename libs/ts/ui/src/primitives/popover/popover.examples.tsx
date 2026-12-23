import { ChevronLeft, ChevronRight, Link } from "lucide-react";
import { useRef, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Button } from "../button";
import { CopyButton } from "../copy-button";
import { Input } from "../input";
import { LtrValue } from "../ltr-value";
import { StateChip } from "../state-chip";
import {
  Popover,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
  type PopoverProps,
} from "./popover";
import styles from "./popover-examples.module.css";

type SharePopoverExampleProps = Pick<
  PopoverProps,
  "defaultOpen" | "presentation"
> & {
  goal?: string;
  space?: string;
  owner?: string;
  due?: string;
  status?: ReactNode;
  progress?: ReactNode;
  phone?: boolean;
  renderFrame?: (body: ReactNode) => ReactNode;
  disabled?: boolean;
  copied?: boolean;
  url?: string;
};

function ShareLinkFields({
  goal,
  space,
  url,
  copied: initiallyCopied,
}: {
  goal: string;
  space: string;
  url: string;
  copied: boolean;
}) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <>
      <PopoverTitle className={styles.title}>Link to {goal}</PopoverTitle>
      <Input
        ref={input}
        dir="ltr"
        className={styles.link}
        aria-label={`Link to ${goal}`}
        value={url}
        readOnly
        onFocus={(event) => {
          event.currentTarget.select();
        }}
      />
      <PopoverDescription className={styles.description}>
        People who can open {space} can open it.
      </PopoverDescription>
      <CopyButton
        className={styles.inlineCopy}
        iconOnly
        label="Copy link"
        size="sm"
        text={url}
        selectionRef={input}
        defaultState={initiallyCopied ? "copied" : "idle"}
        copiedAnnouncement="Link copied"
        failureAnnouncement="Couldn't copy. The link is selected; copy it by hand."
      />
      <CopyButton
        className={styles.sheetCopy}
        variant="primary"
        size="touch"
        label="Copy link"
        text={url}
        selectionRef={input}
        defaultState={initiallyCopied ? "copied" : "idle"}
        copiedAnnouncement="Link copied"
        failureAnnouncement="Couldn't copy. The link is selected; copy it by hand."
      />
    </>
  );
}

export function SharePopoverExample({
  goal = "Vendor payments",
  space = "Ops & support",
  owner = "Dana Brooks",
  due = "Dec 5",
  status,
  progress,
  phone = false,
  renderFrame,
  disabled = false,
  copied = false,
  url = "lorebay.example.com/rowanfield/ops/goals/vendor-payments",
  ...args
}: SharePopoverExampleProps) {
  const body = (
    <Popover {...args}>
      <div className={styles.header} data-phone={phone || undefined}>
        <div className={styles.identity}>
          <p className={styles.breadcrumb}>
            {space}
            {!phone && (
              <>
                <Icon icon={ChevronRight} />
                Goals
              </>
            )}
          </p>
          <h1 className={styles.goal}>{goal}</h1>
          <p className={styles.metadata}>
            {status ?? <StateChip tone="risk">At risk</StateChip>}
            <span>
              {owner} · due {due}
            </span>
          </p>
          {phone &&
            (progress ?? (
              <span
                role="img"
                aria-label="Checks 2 of 5"
                className={styles.progress}
              >
                <span className={styles.track} aria-hidden="true" />
                <span aria-hidden="true">
                  <LtrValue>2 of 5</LtrValue>
                </span>
              </span>
            ))}
        </div>
        <PopoverTrigger
          className={styles.share}
          disabled={disabled}
          render={<Button leadingIcon={Link} size={phone ? "md" : "sm"} />}
        >
          Share
        </PopoverTrigger>
      </div>
      <PopoverContent className={styles.panel} align="end" sideOffset={6}>
        <ShareLinkFields goal={goal} space={space} url={url} copied={copied} />
      </PopoverContent>
    </Popover>
  );

  return renderFrame ? (
    renderFrame(body)
  ) : (
    <main className={styles.stage} data-phone={phone || undefined}>
      {phone && (
        <div className={styles.back}>
          <Icon icon={ChevronLeft} />
          Goals
        </div>
      )}
      {body}
    </main>
  );
}
