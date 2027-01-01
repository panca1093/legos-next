declare module 'virtual:legos-design-system' {
  type Component<Props, Extra = unknown> = import('react').ComponentType<Props & Extra & {
    className?: string;
    style?: import('react').CSSProperties;
  }>;
  export const AgentMark: Component<import('../../docs/design-system/components').AgentMarkProps>;
  export const Button: Component<import('../../docs/design-system/components').ButtonProps, {
    title?: string;
    type?: 'button' | 'submit' | 'reset';
  }>;
  export const DiffView: Component<import('../../docs/design-system/components').DiffViewProps>;
  export const Field: Component<import('../../docs/design-system/components').FieldProps, {
    id?: string;
    autoFocus?: boolean;
    inputMode?: import('react').HTMLAttributes<HTMLInputElement>['inputMode'];
    maxLength?: number;
  }>;
  export const Icon: Component<import('../../docs/design-system/components').IconProps>;
  export const IconButton: Component<import('../../docs/design-system/components').IconButtonProps>;
  export const Meter: Component<import('../../docs/design-system/components').MeterProps>;
  export const TourHint: Component<import('../../docs/design-system/components').TourHintProps>;
  export const QuickReplies: Component<import('../../docs/design-system/components').QuickRepliesProps>;
  export const Switch: Component<import('../../docs/design-system/components').SwitchProps>;
  export function Select<T extends string>(props: Omit<import('../../docs/design-system/components').SelectProps, 'value' | 'options' | 'onChange'> & {
    value: T; options: readonly { id: T; label: string; note?: string; disabled?: boolean }[]; onChange: (id: T) => void; className?: string;
  }): import('react').ReactElement;
  export const Choice: Component<import('../../docs/design-system/components').ChoiceProps>;
  export const Combobox: Component<import('../../docs/design-system/components').ComboboxProps>;
  export const Segmented: Component<import('../../docs/design-system/components').SegmentedProps>;
  export const Status: Component<import('../../docs/design-system/components').StatusProps>;
  export const AgentCharacter: Component<import('../../docs/design-system/components').AgentCharacterProps>;
  export const ChatCorner: Component<import('../../docs/design-system/components').ChatCornerProps>;
  export const Checklist: Component<import('../../docs/design-system/components').ChecklistProps>;
  export const MessageActions: Component<import('../../docs/design-system/components').MessageActionsProps>;
  export const QueuedMessage: Component<import('../../docs/design-system/components').QueuedMessageProps>;
  export const Quote: Component<import('../../docs/design-system/components').QuoteProps>;
  export const ContextPopover: Component<import('../../docs/design-system/components').ContextPopoverProps>;
  export const FileTile: Component<import('../../docs/design-system/components').FileTileProps>;
  export const SendButton: Component<import('../../docs/design-system/components').SendButtonProps>;
  export const ComposerChip: Component<import('../../docs/design-system/components').ComposerChipProps>;
  export const AgentPicker: Component<import('../../docs/design-system/components').AgentPickerProps>;
  export const EffortPicker: Component<import('../../docs/design-system/components').EffortPickerProps>;
  export const WorkContext: Component<import('../../docs/design-system/components').WorkContextProps>;
  export const ComposerMenu: Component<import('../../docs/design-system/components').ComposerMenuProps>;
  export const GoalCard: Component<import('../../docs/design-system/components').GoalCardProps>;
  export const Kbd: Component<import('../../docs/design-system/components').KbdProps>;
  export const Tag: Component<import('../../docs/design-system/components').TagProps>;
  export const UpdateCard: Component<import('../../docs/design-system/components').UpdateCardProps>;
}

declare module 'virtual:legos-design-system.css' {}
