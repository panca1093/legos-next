declare module 'virtual:legos-design-system' {
  type Component<Props, Extra = unknown> = import('react').ComponentType<Props & Extra & {
    className?: string;
    style?: import('react').CSSProperties;
  }>;
  export const AgentMark: Component<import('../../design/system/components').AgentMarkProps>;
  export const Button: Component<import('../../design/system/components').ButtonProps, {
    title?: string;
    type?: 'button' | 'submit' | 'reset';
  }>;
  export const DiffView: Component<import('../../design/system/components').DiffViewProps>;
  export const Field: Component<import('../../design/system/components').FieldProps, {
    id?: string;
    autoFocus?: boolean;
    inputMode?: import('react').HTMLAttributes<HTMLInputElement>['inputMode'];
    maxLength?: number;
  }>;
  export const Icon: Component<import('../../design/system/components').IconProps>;
  export const IconButton: Component<import('../../design/system/components').IconButtonProps>;
  export const Meter: Component<import('../../design/system/components').MeterProps>;
  export const TourHint: Component<import('../../design/system/components').TourHintProps>;
  export const QuickReplies: Component<import('../../design/system/components').QuickRepliesProps>;
  export const Switch: Component<import('../../design/system/components').SwitchProps>;
  export function Select<T extends string>(props: Omit<import('../../design/system/components').SelectProps, 'value' | 'options' | 'onChange'> & {
    value: T; options: readonly { id: T; label: string; note?: string; disabled?: boolean }[]; onChange: (id: T) => void; className?: string;
  }): import('react').ReactElement;
  export const Segmented: Component<import('../../design/system/components').SegmentedProps>;
  export const Status: Component<import('../../design/system/components').StatusProps>;
  export const AgentCharacter: Component<import('../../design/system/components').AgentCharacterProps>;
  export const ApprovalCard: Component<import('../../design/system/components').ApprovalCardProps>;
  export const ChatCorner: Component<import('../../design/system/components').ChatCornerProps>;
  export const Checklist: Component<import('../../design/system/components').ChecklistProps>;
  export const Composer: Component<import('../../design/system/components').ComposerProps>;
  export const MessageActions: Component<import('../../design/system/components').MessageActionsProps>;
  export const QueuedMessage: Component<import('../../design/system/components').QueuedMessageProps>;
  export const SendButton: Component<import('../../design/system/components').SendButtonProps>;
  export const ComposerChip: Component<import('../../design/system/components').ComposerChipProps>;
  export const AgentPicker: Component<import('../../design/system/components').AgentPickerProps>;
  export const EffortPicker: Component<import('../../design/system/components').EffortPickerProps>;
  export const WorkContext: Component<import('../../design/system/components').WorkContextProps>;
  export const ComposerMenu: Component<import('../../design/system/components').ComposerMenuProps>;
  export const GoalCard: Component<import('../../design/system/components').GoalCardProps>;
  export const Kbd: Component<import('../../design/system/components').KbdProps>;
  export const NewThreadLanding: Component<import('../../design/system/components').NewThreadLandingProps>;
  export const PromptBar: Component<import('../../design/system/components').PromptBarProps>;
  export const StatusBar: Component<import('../../design/system/components').StatusBarProps>;
  export const Stepper: Component<import('../../design/system/components').StepperProps>;
  export const Timeline: Component<import('../../design/system/components').TimelineProps>;
  export const Tag: Component<import('../../design/system/components').TagProps>;
  export const TypeTag: Component<import('../../design/system/components').TypeTagProps>;
  export const UpdateCard: Component<import('../../design/system/components').UpdateCardProps>;
  export const UsageList: Component<import('../../design/system/components').UsageListProps>;
}

declare module 'virtual:legos-design-system.css' {}
