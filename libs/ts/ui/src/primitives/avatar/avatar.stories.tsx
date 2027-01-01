import type { Meta, StoryObj } from "@storybook/react-vite";
import avatarImage from "../../../design/brand/logo/src/lorebay-avatar-teal.svg";
import {
  Avatar,
  type AvatarProps,
  AvatarImage,
  AvatarFallback,
} from "./avatar";
import { AvatarStack, type AvatarStackPerson } from "./avatar-stack";
import { VisuallyHidden } from "../visually-hidden";
import styles from "./avatar-stories.module.css";

const meta = {
  title: "Primitives/Avatar",
  component: Avatar,
  tags: ["autodocs"],
} satisfies Meta<typeof Avatar>;
export default meta;
type Story = StoryObj<typeof meta>;

const sizes = [
  ["xs", 20],
  ["sm", 24],
  ["md", 32],
  ["lg", 48],
  ["profile", 64],
] as const;
const elena = { name: "Elena Ortiz", email: "elena@rowanfield.example" };
const remy = { name: "Remy Vale", email: "remy@rowanfield.example" };
const longPerson = {
  name: "Maximiliana Oyelaran-Featherstonehaugh",
  email: "elena.ortiz.operations.lead-release-coordination@rowanfield.example",
};
const longAddress =
  "maria.fernanda.oliveira-castellanos+regional-operations@rowanfield.example";
const opsNames = [
  elena.name,
  "Miles Carter",
  "Alex Novak",
  "Noor Haddad",
  "Kofi Mensah",
  "Dana Brooks",
  "Priya Nair",
  "Ana Reyes",
  "Jonas Weber",
  "Grace Liu",
  "Omar Farah",
  "Ravi Shah",
  "Aiko Tanaka",
  "Bruno Costa",
  "Chloe Martin",
  "Dmitri Volkov",
  "Elena Russo",
  "Femi Adeyemi",
  "Gustavo Lima",
  "Hana Kim",
  "Ivan Petrov",
  "Jana Novak",
  "Karim Haddad",
  "Lena Fischer",
  "Mateo Rossi",
  "Nadia Ali",
  "Oskar Berg",
  "Paula Ortiz",
  "Quinn Murphy",
  "Rosa Diaz",
  "Sven Larsen",
  "Tara Singh",
  "Umar Sheikh",
  "Vera Kowal",
  "Wes Carter",
  "Ximena Soto",
  "Yusuf Demir",
  "Zoe Clarke",
  "Arjun Mehta",
  "Bea Lindqvist",
];

function opsPeople(count: number, worst = false): AvatarStackPerson[] {
  return opsNames.slice(0, count).map((id) => {
    const name =
      worst && id === "Noor Haddad"
        ? longPerson.name
        : worst && id === "Kofi Mensah"
          ? "王小明"
          : worst && id === "Ravi Shah"
            ? longAddress
            : id;
    return {
      id,
      name,
      initials: name.charAt(0).toLocaleUpperCase(),
      detail: id === elena.name ? "You" : undefined,
    };
  });
}

function Face({
  name,
  variant,
  size,
}: {
  name: string;
  variant?: AvatarProps["variant"];
  size?: AvatarProps["size"];
}) {
  return (
    <Avatar aria-hidden="true" variant={variant} size={size}>
      <AvatarFallback>{name.charAt(0).toLocaleUpperCase()}</AvatarFallback>
    </Avatar>
  );
}

export const ProfileFaceOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <main>
      <VisuallyHidden render={<h1 />}>Profile avatar</VisuallyHidden>
      <Face name={"Наталья Александровна Соколова"} size="profile" />
      <span>{"Наталья Александровна Соколова"}</span>
    </main>
  ),
};

function AvatarVariants({
  pale = false,
  worst = false,
}: {
  pale?: boolean;
  worst?: boolean;
}) {
  const current = worst ? longPerson : elena;
  const setupName = worst ? longAddress : remy.name;
  const setupEmail = worst ? longAddress : remy.email;
  return (
    <ul className={styles.members} aria-label="Avatar variants">
      <li>
        <Face name={current.name} />
        <span className={styles.memberName}>
          <b>
            {current.name} <span>(you)</span>
          </b>
          <small>{current.email}</small>
        </span>
      </li>
      <li>
        <Face name={setupName} variant={pale ? "pale" : "hollow"} />
        <span className={styles.memberName}>
          <b>{pale ? setupEmail : setupName}</b>
          <small>
            {pale ? "Setup pending" : worst ? "No name yet" : setupEmail}
          </small>
        </span>
        {!pale && <span className={styles.memberState}>Setup pending</span>}
      </li>
    </ul>
  );
}

function StackExample({
  count,
  worst = false,
  phone = false,
  open = false,
}: {
  count: number;
  worst?: boolean;
  phone?: boolean;
  open?: boolean;
}) {
  const peopleCount = `${String(count)} ${count === 1 ? "person" : "people"}`;
  return (
    <div className={styles.stackExample}>
      {!phone && (
        <span className={styles.memberName}>
          <b>Customer research</b>
          <small>{peopleCount} · 4 agents</small>
        </span>
      )}
      <AvatarStack
        people={opsPeople(count, worst)}
        label={`${peopleCount} in Ops`}
        summary={phone ? peopleCount : undefined}
        presentation={phone ? "sheet" : "popover"}
        defaultOpen={open}
      />
    </div>
  );
}

const initials = (
  <AvatarFallback>
    <span aria-hidden="true">S</span>
    <VisuallyHidden>Elena Ortiz</VisuallyHidden>
  </AvatarFallback>
);

export const Image: Story = {
  render: (args) => (
    <Avatar {...args}>
      <AvatarImage
        src={typeof avatarImage === "string" ? avatarImage : avatarImage.src}
        alt="Lorebay"
      />
      {initials}
    </Avatar>
  ),
};

export const FailedImage: Story = {
  render: (args) => (
    <Avatar {...args}>
      <AvatarImage src="data:image/png;base64,invalid" alt="Elena Ortiz" />
      {initials}
    </Avatar>
  ),
};

export const Faces: Story = {
  render: () => (
    <div className={styles.faces}>
      <div
        className={styles.sizes}
        role="img"
        aria-label="Elena’s face and Remy’s hollow face at sizes xs, sm, md and lg"
      >
        <span aria-hidden="true">{elena.name}</span>
        {sizes.map(([size]) => (
          <Face key={size} name={elena.name} size={size} />
        ))}
        <span aria-hidden="true">{remy.name}, setup pending</span>
        {sizes.map(([size]) => (
          <Face key={size} name={remy.name} size={size} variant="hollow" />
        ))}
        <span aria-hidden="true" />
        {sizes.map(([size, length]) => (
          <small key={size} aria-hidden="true">
            {size} · {length}
          </small>
        ))}
      </div>
      <AvatarVariants />
    </div>
  ),
};

export const TwoInitials: Story = {
  render: () => (
    <div className={styles.faces}>
      <div
        className={styles.sizes}
        role="img"
        aria-label="Two-letter initials at sizes xs, sm, md, lg and profile"
      >
        <span aria-hidden="true">{elena.name}</span>
        {sizes.map(([size]) => (
          <Avatar key={size} aria-hidden="true" size={size}>
            <AvatarFallback>EO</AvatarFallback>
          </Avatar>
        ))}
        <span aria-hidden="true">{remy.name}</span>
        {sizes.map(([size]) => (
          <Avatar key={size} aria-hidden="true" size={size} variant="hollow">
            <AvatarFallback>RV</AvatarFallback>
          </Avatar>
        ))}
        <span aria-hidden="true" />
        {sizes.map(([size, length]) => (
          <small key={size} aria-hidden="true">
            {size} · {length}
          </small>
        ))}
      </div>
    </div>
  ),
};

export const PaleFace: Story = { render: () => <AvatarVariants pale /> };

export const Disabled: Story = {
  render: (args) => (
    <Avatar
      {...args}
      render={<button type="button" disabled aria-label="Elena Ortiz" />}
    >
      <AvatarFallback aria-hidden="true">S</AvatarFallback>
    </Avatar>
  ),
};

export const LongContent: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.faces}>
      <AvatarVariants worst />
      <AvatarVariants worst pale />
    </div>
  ),
};

export const Stack: Story = { render: () => <StackExample count={12} /> };
export const OpenStack: Story = {
  render: () => <StackExample count={12} open />,
};
export const SmallStacks: Story = {
  render: () => (
    <div className={styles.smallStacks}>
      <StackExample count={1} />
      <StackExample count={2} />
      <StackExample count={5} />
    </div>
  ),
};
export const LargeStack: Story = {
  render: () => <StackExample count={40} worst open />,
};

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <StackExample count={12} phone />,
};

export const OpenOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <StackExample count={12} phone open />,
};
