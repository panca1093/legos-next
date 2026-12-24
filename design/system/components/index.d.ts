/* Legos Studio components, exposed as window.Legos. React 18. */
type IconName = "home"|"inbox"|"spaces"|"agents"|"settings"|"sun"|"moon"|"search"|"plus"|"userPlus"|"check"|"x"|"alert"|"play"|"pause"|"branch"|"merge"|"folder"|"chat"|"repo"|"file"|"terminal"|"compass"|"shield"|"feather"|"hammer"|"pencil"|"steer"|"fork"|"arrowUp"|"arrowRight"|"arrowLeft"|"chevronRight"|"chevronDown"|"clock"|"coins"|"brain"|"link"|"server"|"plug"|"paperclip"|"eye"|"more"|"command"|"target"|"flag"|"refresh"|"lock"|"user"|"sidebar"|"panelRight"|"sparkle"|"book"|"globe"|"wifi"|"copy"|"board"|"table"|"scale"|"zap"|"pr"|"send"|"spinner"|"dot"|"apple";
type RunState = "working"|"needs"|"done"|"failed"|"queued";
type Role = "planner"|"builder"|"reviewer"|"writer"|"researcher";
export interface IconProps { name: IconName; size?: number; stroke?: number; label?: string; className?: string }
export interface ButtonProps { variant?: "primary"|"accent"|"quiet"|"ghost"|"danger"; size?: "sm"|"md"|"lg"; icon?: IconName; trailing?: IconName; disabled?: boolean; busy?: boolean; onClick?: () => void; children?: React.ReactNode }
export interface IconButtonProps { icon: IconName; label: string; pressed?: boolean; dot?: boolean; size?: "sm"|"md"; reveal?: boolean | string; expanded?: boolean; disabled?: boolean; onClick?: () => void }
export interface SwitchProps { checked: boolean; label: string; disabled?: boolean; onChange?: (next: boolean) => void }
export interface SelectProps { label: string; value: string; options: readonly { id: string; label: string; note?: string; disabled?: boolean }[]; onChange: (id: string) => void; placeholder?: string; align?: "left"|"right"; disabled?: boolean }
export interface StatusProps { state: RunState; compact?: boolean; children?: React.ReactNode }
export interface Character { src: string; anim?: string }
export interface AgentCharacterProps { src: string; anim?: string; size?: "sm"|"md"|"lg"; still?: boolean; alt?: string }
export interface AgentMarkProps { name: string; role?: Role; engine?: string; character?: Character; size?: "sm"|"md"|"lg"; active?: boolean; working?: boolean; iconOnly?: boolean }
export interface ChatCornerProps { agents: AgentMarkProps[]; extra?: React.ReactNode; onSettings?: (() => void) | null }
export interface FieldProps { label?: string; value?: string; defaultValue?: string; onChange?: (e: any) => void; placeholder?: string; hint?: string; error?: string; icon?: IconName; mono?: boolean; trailing?: React.ReactNode }
export interface SegmentedProps { options: (string | { value: string; label: string; icon?: IconName })[]; value: string; onChange?: (v: string) => void; label?: string }
export interface TypeTagProps { type: "code"|"doc"|"research"|"decision"|"ops"|"data"; iconOnly?: boolean }
export interface TagProps { children: React.ReactNode }
export interface KbdProps { children: React.ReactNode }
export interface MeterProps { value: number; max?: number; label?: string; detail?: string; warnAt?: number }
export interface Check { text: React.ReactNode; state?: "pending"|"running"|"met"|"failed"; by?: string }
export interface ChecklistProps { items: Check[] }
export interface ApprovalCardProps { command: string; title?: string; reason?: string; cwd?: string; agent?: { name: string; role?: Role }; decision?: "once"|"always"|"deny"|null; onDecide?: (d: "once"|"always"|"deny") => void; alwaysLabel?: string }
export interface GoalCardProps { title: string; needs?: boolean; state?: RunState; stateLabel?: string; summary?: string; checks?: Check[]; jobs?: { agent: string; role?: Role; task: string; branch: string }[]; budget?: { used: number; max: number }; actions?: React.ReactNode }
export interface TimelineProps { items: { text: React.ReactNode; state?: RunState; time?: string }[] }
export interface DiffViewProps { path: string; lines: { n?: number; t?: "+"|"-"; code?: string; html?: string; note?: { agent: string; role?: Role; text: string } }[] }
export interface ComposerChipProps { label: React.ReactNode; icon?: IconName; detail?: string; menu?: boolean; title?: string; disabled?: boolean; ariaLabel?: string; expanded?: boolean; onClick?: () => void }
export interface ComposerMenuProps { label: React.ReactNode; title: string; options: { id: string; label: string; note?: string; disabled?: boolean }[]; value: string; onChange: (id: string) => void; icon?: IconName; detail?: string; disabled?: boolean; align?: "left"|"right" }
export interface AgentPickerProps { agents: { id: string; name: string; avatar?: React.ReactNode; outside?: boolean }[]; value: string; onChange: (id: string) => void; spaceName?: string; disabled?: boolean }
export interface EffortPickerProps { options?: { id: string; name?: string }[]; value?: string; onChange: (id: string) => void; onOpen?: () => void; note?: string; disabled?: boolean }
export interface WorkContextProps { icon?: IconName; title?: string; children: React.ReactNode }
export interface UpdateCardProps { latest: string; phase?: "available"|"installing"|"restarting"|"failed"; progress?: number; floating?: boolean; onUpdate?: () => void; onSkip?: (() => void) | null }
export interface NewThreadLandingProps { subject?: "agent"|"repo"|"space"; eyebrow?: React.ReactNode; title: React.ReactNode; sub?: React.ReactNode; avatar?: React.ReactNode; composer: React.ReactNode; starters?: { label: string; sample: string; icon?: IconName; onPick?: () => void }[]; footer?: React.ReactNode; className?: string; style?: React.CSSProperties }
export interface QuickRepliesProps { options: { label: string; onClick?: () => void }[] }
export interface TourHintProps { title: string; body: string; step: number; total: number; onNext?: () => void; onSkip?: () => void }
export interface ComposerProps { studio?: boolean; autoGrow?: boolean; value?: string; defaultValue?: string; onChange?: (v: string) => void; onSend?: (text: string) => void; placeholder?: string; context?: { label: string; icon?: IconName; menu?: boolean }[] | React.ReactNode; onAttach?: (() => void) | null; model?: { label: string; detail?: string; menu?: boolean } | React.ReactNode; access?: string | React.ReactNode; rows?: number; maxLength?: number; autoFocus?: boolean; disabled?: boolean; ariaLabel?: string; sendLabel?: string; onStop?: () => void }
export interface SendButtonProps { onStop?: () => void; onClick?: () => void; type?: "button" | "submit"; disabled?: boolean; label?: string; title?: string; size?: number }
export interface MessageActionsProps { time?: React.ReactNode; align?: "start" | "end"; copyText?: string; onEdit?: () => void; onFork?: () => void; className?: string; style?: React.CSSProperties }
export interface QueuedMessageProps { children: React.ReactNode; onEdit?: () => void; onSteer?: () => void; steerLabel?: string; className?: string; style?: React.CSSProperties }
export interface StepperProps { steps: string[]; current: number; horizontal?: boolean; freeNav?: boolean; onSelect?: (i: number) => void }
export interface PromptBarProps { dir: string; branch: string; modified?: number; prefix?: string }
export interface UsageItem { name: string; plan?: string; pct: number; reset: string; windows?: { label: string; pct: number; reset: string }[] }
export interface UsageListProps { items: UsageItem[]; defaultOpen?: string | null }
export interface StatusBarProps { usage?: { name: string; mark: string; pct: number }[]; host: string; needs?: number; terminalOpen?: boolean; onNeeds?: () => void; onTerminal?: () => void }
export interface AppRowProps { name: string; line: string; state?: "Connected" | "Allowed" | "Sign in again"; onAdd?: () => void }
