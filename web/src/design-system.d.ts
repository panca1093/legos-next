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
  export const Segmented: Component<import('../../design/system/components').SegmentedProps>;
  export const Status: Component<import('../../design/system/components').StatusProps>;
}

declare module 'virtual:legos-design-system.css' {}
