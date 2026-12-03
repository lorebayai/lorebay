import type { Meta, StoryObj } from "@storybook/react-vite";
import styles from "./product-frame-stories.module.css";
import {
  FrameAvatar,
  FrameBlock,
  FrameChip,
  FrameLine,
  FrameText,
  ProductFrame,
} from "./product-frame";

export const frameExamples = {
  members: (
    <ProductFrame label="Space members with Owner, Admin and Contributor roles">
      <FrameAvatar cx={48} cy={61} />
      <FrameLine x={76} y={57} width={126} />
      <FrameChip x={270} y={49} width={94} tone="primary">
        Owner
      </FrameChip>
      <FrameAvatar cx={48} cy={125} />
      <FrameLine x={76} y={121} width={146} />
      <FrameChip x={270} y={113} width={94}>
        Admin
      </FrameChip>
      <FrameAvatar cx={48} cy={189} />
      <FrameLine x={76} y={185} width={106} />
      <FrameChip x={270} y={177} width={94}>
        Contributor
      </FrameChip>
    </ProductFrame>
  ),
  join: (
    <ProductFrame label="Agents joining, with Waiting and Joined statuses">
      <FrameLine x={36} y={85} width={166} />
      <FrameChip x={270} y={77} width={94}>
        Waiting
      </FrameChip>
      <FrameAvatar cx={48} cy={161} />
      <FrameLine x={76} y={157} width={146} />
      <FrameChip x={270} y={149} width={94} tone="success">
        Joined
      </FrameChip>
    </ProductFrame>
  ),
  plans: (
    <ProductFrame label="Starter, Crew and Fleet plans, with Crew marked Selected">
      <FrameBlock x={20} y={44} width={112} height={162} tone="raised" />
      <FrameText x={34} y={78}>
        Starter
      </FrameText>
      <FrameLine x={34} y={95} width={68} />
      <FrameLine x={34} y={113} width={53} />
      <FrameBlock
        x={144}
        y={44}
        width={112}
        height={162}
        tone="primary-subtle"
      />
      <FrameText x={158} y={78}>
        Crew
      </FrameText>
      <FrameLine x={158} y={95} width={68} />
      <FrameLine x={158} y={113} width={53} />
      <FrameChip x={158} y={163} width={84}>
        Selected
      </FrameChip>
      <FrameBlock x={268} y={44} width={112} height={162} tone="raised" />
      <FrameText x={282} y={78}>
        Fleet
      </FrameText>
      <FrameLine x={282} y={95} width={68} />
      <FrameLine x={282} y={113} width={53} />
    </ProductFrame>
  ),
  inbox: (
    <ProductFrame label="Inbox with two notifications marked New">
      <FrameAvatar cx={48} cy={47} />
      <FrameLine x={76} y={35} width={146} />
      <FrameLine x={76} y={51} width={112} />
      <FrameChip x={302} y={35} width={62} tone="primary">
        New
      </FrameChip>
      <FrameAvatar cx={48} cy={99} />
      <FrameLine x={76} y={87} width={138} />
      <FrameLine x={76} y={103} width={96} />
      <FrameChip x={302} y={87} width={62} tone="primary">
        New
      </FrameChip>
      <FrameAvatar cx={48} cy={151} />
      <FrameLine x={76} y={139} width={156} />
      <FrameLine x={76} y={155} width={98} />
      <FrameAvatar cx={48} cy={203} />
      <FrameLine x={76} y={191} width={128} />
      <FrameLine x={76} y={207} width={106} />
    </ProductFrame>
  ),
};

const meta = {
  title: "Marketing/ProductFrame",
  component: ProductFrame,
  tags: ["autodocs"],
  excludeStories: ["frameExamples"],
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <div className={styles.storyFrame}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof ProductFrame>;

export default meta;
type Story = StoryObj;

export const Members: Story = { render: () => frameExamples.members };
export const Join: Story = { render: () => frameExamples.join };
export const Plans: Story = { render: () => frameExamples.plans };
export const Inbox: Story = { render: () => frameExamples.inbox };

export const LongKeyWords: Story = {
  render: () => (
    <ProductFrame label="Changes requested and Workspace administrator">
      <FrameBlock x={36} y={73} width={118} height={24} />
      <FrameChip x={198} y={73} width={166} tone="warning">
        Changes requested
      </FrameChip>
      <FrameBlock x={36} y={153} width={102} height={24} tone="hover" />
      <FrameChip x={198} y={153} width={166}>
        Workspace administrator
      </FrameChip>
    </ProductFrame>
  ),
};

export const OnPhone: Story = {
  render: () => frameExamples.members,
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};

export const NarrowColumn: Story = {
  render: () => (
    <div className={styles.narrowColumn}>
      <ProductFrame
        label="Space members, including an Owner"
        width={280}
        height={175}
      >
        <FrameAvatar cx={32} cy={40} />
        <FrameLine x={56} y={36} width={96} />
        <FrameChip x={180} y={28} width={80} tone="primary">
          Owner
        </FrameChip>
        <FrameAvatar cx={32} cy={87} />
        <FrameLine x={56} y={83} width={112} />
        <FrameAvatar cx={32} cy={135} />
        <FrameLine x={56} y={131} width={82} />
      </ProductFrame>
    </div>
  ),
};
