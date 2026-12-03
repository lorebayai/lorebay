import { ArrowDown, Ellipsis } from "lucide-react";
import { useEffect, useId, useState } from "react";
import { Icon } from "../../icon";
import { loadingDelayMs } from "../../styles/tokens";
import { Avatar, AvatarFallback } from "../avatar";
import { Checkbox, CheckboxIndicator } from "../checkbox";
import { IconButton } from "../icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuTrigger,
} from "../menu";
import { Skeleton } from "../skeleton";
import { createToaster, Toast, ToastRegion, ToastTitle } from "../toast";
import { VisuallyHidden } from "../visually-hidden";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "./table";
import styles from "./table-stories.module.css";

type Member = {
  name: string;
  email: string;
  role: "Admin" | "Member";
  agents: number;
  joined: string;
  lockedReason?: string;
};

const people: Member[] = [
  {
    name: "Jordan Ellis",
    email: "jordan@rowanfield.example",
    role: "Admin",
    agents: 0,
    joined: "Feb 3",
    lockedReason: "Set in the server's configuration.",
  },
  {
    name: "Alex Novak",
    email: "alex@rowanfield.example",
    role: "Admin",
    agents: 1,
    joined: "Feb 3",
  },
  {
    name: "Dana Brooks",
    email: "dana@rowanfield.example",
    role: "Member",
    agents: 0,
    joined: "Jun 5",
  },
  {
    name: "Priya Nair",
    email: "priya@rowanfield.example",
    role: "Member",
    agents: 1,
    joined: "Jul 1",
  },
  {
    name: "Miles Carter",
    email: "miles@rowanfield.example",
    role: "Member",
    agents: 2,
    joined: "Apr 2",
  },
  {
    name: "Noor Haddad",
    email: "noor@rowanfield.example",
    role: "Member",
    agents: 0,
    joined: "Sep 14",
  },
];

const worstPeople: Member[] = [
  {
    name: "Maria-Fernanda Oliveira-Castellanos",
    email: "maria.fernanda.oliveira-castellanos@rowanfield.example",
    role: "Member",
    agents: 3,
    joined: "Jan 14",
  },
  {
    name: "Al",
    email: "al@rowanfield.example",
    role: "Member",
    agents: 1,
    joined: "Feb 6",
  },
  {
    name: "Søren Ødegård-Nyström",
    email: "soren@rowanfield.example",
    role: "Member",
    agents: 2,
    joined: "Feb 20",
  },
  {
    name: "王小明",
    email: "xiaoming@rowanfield.example",
    role: "Member",
    agents: 1,
    joined: "Mar 9",
  },
  {
    name: "Kofi Mensah",
    email: "kofi@rowanfield.example",
    role: "Member",
    agents: 0,
    joined: "Apr 11",
  },
];

const columns = {
  name: {
    label: "Name",
    first: "ascending",
    compare: (a: Member, b: Member) => a.name.localeCompare(b.name),
  },
  role: {
    label: "Role",
    first: "ascending",
    compare: (a: Member, b: Member) =>
      a.role.localeCompare(b.role) || a.name.localeCompare(b.name),
  },
  agents: {
    label: "Agents",
    first: "descending",
    compare: (a: Member, b: Member) =>
      a.agents - b.agents || a.name.localeCompare(b.name),
  },
  joined: {
    label: "Joined",
    first: "descending",
    compare: (a: Member, b: Member) =>
      Date.parse(`${a.joined} 2026`) - Date.parse(`${b.joined} 2026`),
  },
} as const;

type Direction = "ascending" | "descending";
type Column = keyof typeof columns;

function MemberActions({
  member,
  container,
  readOnly,
  notify,
}: {
  member: Member;
  container: HTMLElement | null;
  readOnly: boolean;
  notify: (message: string) => void;
}) {
  const reasonId = useId();
  const { lockedReason } = member;

  return (
    <Menu>
      <MenuTrigger
        render={
          <IconButton icon={Ellipsis} label={`More for ${member.name}`} />
        }
      />
      <MenuContent
        align="end"
        aria-label={`Actions for ${member.name}`}
        container={container}
      >
        {!readOnly && (
          <MenuItem
            value="role"
            onSelect={() => {
              notify("Change role: the confirm step opens here");
            }}
          >
            Change role…
          </MenuItem>
        )}
        <MenuItem
          value="copy-email"
          onSelect={() => {
            notify(`Copied ${member.email}`);
          }}
        >
          Copy email
        </MenuItem>
        {!readOnly && (
          <>
            <MenuSeparator />
            <MenuItem
              value="remove"
              label="Remove from Rowanfield…"
              aria-label="Remove from Rowanfield…"
              variant="danger"
              disabled={Boolean(lockedReason)}
              aria-describedby={lockedReason ? reasonId : undefined}
              onSelect={() => {
                notify("Remove from Rowanfield: the confirm step opens here");
              }}
            >
              Remove from Rowanfield…
            </MenuItem>
            {lockedReason && (
              <span className={styles.reason} id={reasonId}>
                {lockedReason}
              </span>
            )}
          </>
        )}
      </MenuContent>
    </Menu>
  );
}

function MemberEmail({ email }: { email: string }) {
  const [element, setElement] = useState<HTMLSpanElement | null>(null);
  const [truncated, setTruncated] = useState(false);

  useEffect(() => {
    if (!element) return;
    const observer = new ResizeObserver(() => {
      if (element.ownerDocument.activeElement === element) return;
      setTruncated(element.scrollWidth > element.clientWidth);
    });
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [element, email]);

  return (
    <span
      ref={setElement}
      tabIndex={truncated ? 0 : undefined}
      className={styles.email}
      title={email}
    >
      {email}
    </span>
  );
}

export function MembersExample({
  view = "demo",
  phone = false,
}: {
  view?: "demo" | "worst" | "read-only" | "loading";
  phone?: boolean;
}) {
  const [menuContainer, setMenuContainer] = useState<HTMLElement | null>(null);
  const [showLoading, setShowLoading] = useState(false);
  useEffect(() => {
    if (view !== "loading") return;
    const timer = window.setTimeout(() => {
      setShowLoading(true);
    }, loadingDelayMs);
    return () => {
      window.clearTimeout(timer);
    };
  }, [view]);

  const [sort, setSort] = useState<{ column: Column; direction: Direction }>({
    column: "joined",
    direction: "descending",
  });
  const [sortAnnouncement, setSortAnnouncement] = useState("");
  const [selected, setSelected] = useState(
    () =>
      new Set(
        view === "demo"
          ? ["priya@rowanfield.example", "miles@rowanfield.example"]
          : [],
      ),
  );
  const [toaster] = useState(() => createToaster<string>({ duration: 2200 }));
  useEffect(
    () => () => {
      toaster.dismiss();
    },
    [toaster],
  );

  const readOnly = view === "read-only";
  const large = view === "worst";
  const selectable = !readOnly;
  const rows = large ? [...worstPeople] : [...people];
  if (!(phone && large)) {
    rows.sort(
      (a, b) =>
        columns[sort.column].compare(a, b) *
        (sort.direction === "ascending" ? 1 : -1),
    );
  }
  const sortHead = (column: Column, className?: string, numeric = false) => {
    const { label, first } = columns[column];
    const direction = sort.column === column ? sort.direction : undefined;
    return (
      <TableHead
        aria-sort={direction}
        className={className}
        hideWhenNarrow={numeric}
        align={numeric ? "end" : undefined}
      >
        <button
          type="button"
          className={styles.sort}
          data-direction={direction ?? first}
          onClick={() => {
            const next =
              direction === undefined
                ? first
                : direction === "ascending"
                  ? "descending"
                  : "ascending";
            setSort({ column, direction: next });
            setSortAnnouncement(`Sorted by ${label}, ${next}`);
          }}
        >
          {label}
          <Icon icon={ArrowDown} className={styles.arrow} />
        </button>
      </TableHead>
    );
  };

  return (
    <section
      ref={setMenuContainer}
      className={styles.example}
      data-phone={phone ? "" : undefined}
      data-worst={view === "worst" ? "" : undefined}
      aria-label="Members"
    >
      <header className={styles.title}>
        <h2>Members</h2>
        <span className={styles.count}>
          {large ? "1,284 members" : "18 members"}
        </span>
        {!!selected.size && view !== "loading" && (
          <span className={styles.selection} role="status">
            {selected.size} selected
          </span>
        )}
      </header>
      {view === "loading" ? (
        <div
          role="status"
          className={styles.loading}
          data-loading-visible={showLoading}
        >
          <VisuallyHidden>Loading members</VisuallyHidden>
          {Array.from({ length: 6 }, (_, index) => (
            <div className={styles.skeletonRow} key={index}>
              <Skeleton shape="circle" />
              <div>
                <Skeleton
                  style={{ width: `${String(52 - (index % 3) * 8)}%` }}
                />
                <Skeleton
                  style={{ width: `${String(70 - (index % 2) * 14)}%` }}
                />
              </div>
              <Skeleton className={styles.skeletonEnd} />
            </div>
          ))}
        </div>
      ) : (
        <>
          <Table className={styles.records} aria-label="Members of Rowanfield">
            <TableHeader>
              <TableRow>
                {selectable && (
                  <TableHead className={styles.check} hideWhenNarrow>
                    <Checkbox
                      aria-label="Select all members"
                      checked={
                        selected.size === rows.length ||
                        (selected.size ? "indeterminate" : false)
                      }
                      onCheckedChange={(checked) => {
                        setSelected(
                          new Set(
                            checked === true
                              ? rows.map(({ email }) => email)
                              : [],
                          ),
                        );
                      }}
                    >
                      <CheckboxIndicator />
                    </Checkbox>
                  </TableHead>
                )}
                {sortHead("name")}
                {sortHead("role", styles.role)}
                {sortHead("agents", styles.agents, true)}
                {sortHead("joined", styles.joined, true)}
                <TableHead className={styles.actions}>
                  <VisuallyHidden>Actions</VisuallyHidden>
                </TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {rows.map((member) => {
                const checked = selected.has(member.email);
                return (
                  <TableRow
                    key={member.email}
                    selected={checked}
                    aria-selected={undefined}
                  >
                    {selectable && (
                      <TableCell className={styles.check} hideWhenNarrow>
                        <Checkbox
                          aria-label={`Select ${member.name}`}
                          checked={checked}
                          onCheckedChange={(value) => {
                            setSelected((previous) => {
                              const next = new Set(previous);
                              if (value === true) next.add(member.email);
                              else next.delete(member.email);
                              return next;
                            });
                          }}
                        >
                          <CheckboxIndicator />
                        </Checkbox>
                      </TableCell>
                    )}
                    <TableCell
                      render={<th scope="row" />}
                      className={styles.identity}
                    >
                      <div className={styles.person}>
                        <Avatar size="md" aria-hidden="true">
                          <AvatarFallback>
                            {member.name.charAt(0)}
                          </AvatarFallback>
                        </Avatar>
                        <div className={styles.personText}>
                          <span className={styles.name}>{member.name}</span>
                          <MemberEmail email={member.email} />
                          <span className={styles.summary}>
                            {`${String(member.agents)} agent${member.agents === 1 ? "" : "s"} · ${member.joined}`}
                          </span>
                        </div>
                      </div>
                    </TableCell>
                    <TableCell className={styles.role}>{member.role}</TableCell>
                    <TableCell
                      hideWhenNarrow
                      align="end"
                      className={styles.agents}
                    >
                      {member.agents}
                    </TableCell>
                    <TableCell
                      hideWhenNarrow
                      align="end"
                      className={styles.joined}
                    >
                      {member.joined}
                    </TableCell>
                    <TableCell className={styles.actions}>
                      <MemberActions
                        member={member}
                        container={menuContainer}
                        readOnly={readOnly}
                        notify={(message) => {
                          toaster.dismiss();
                          toaster(message);
                        }}
                      />
                    </TableCell>
                  </TableRow>
                );
              })}
            </TableBody>
          </Table>
          <p className={styles.range}>
            Showing {large ? "5 of 1,284" : "6 of 18"}
          </p>
        </>
      )}
      <VisuallyHidden role="status">{sortAnnouncement}</VisuallyHidden>
      <ToastRegion toaster={toaster} aria-label="Member updates">
        {() => (
          <Toast>
            <ToastTitle />
          </Toast>
        )}
      </ToastRegion>
    </section>
  );
}
