/* Legos Studio components, exposed as window.Legos. React 18. */
type IconName = "home"|"inbox"|"spaces"|"agents"|"settings"|"sun"|"moon"|"search"|"plus"|"userPlus"|"check"|"x"|"alert"|"play"|"pause"|"branch"|"merge"|"folder"|"chat"|"repo"|"file"|"terminal"|"compass"|"shield"|"feather"|"hammer"|"pencil"|"steer"|"fork"|"fileText"|"image"|"quote"|"arrowUp"|"arrowRight"|"arrowLeft"|"chevronRight"|"chevronDown"|"clock"|"coins"|"brain"|"link"|"server"|"plug"|"paperclip"|"eye"|"more"|"command"|"target"|"flag"|"refresh"|"lock"|"user"|"sidebar"|"panelRight"|"sparkle"|"book"|"globe"|"wifi"|"copy"|"board"|"table"|"scale"|"zap"|"pr"|"send"|"spinner"|"dot"|"apple";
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
export interface ChoiceProps { label: string; value: string; options: readonly { id: string; label: string; note?: string; icon?: IconName; media?: React.ReactNode; title?: string; disabled?: boolean }[]; onChange: (id: string) => void; look?: "cards"|"tiles"|"pills"; more?: { label: string; note?: string; title: string; media?: React.ReactNode; on?: boolean; expanded?: boolean; onClick: () => void }; disabled?: boolean }
export interface ComboboxProps { label: string; value: string; options: readonly { id: string; label: string; text?: string; note?: string; group?: string; icon?: IconName; media?: React.ReactNode; disabled?: boolean }[]; onChange: (id: string) => void; placeholder?: string; empty?: string; quiet?: boolean; disabled?: boolean }
export interface TagProps { children: React.ReactNode }
export interface KbdProps { children: React.ReactNode }
export interface MeterProps { value: number; max?: number; label?: string; detail?: string; warnAt?: number }
export interface Check { text: React.ReactNode; state?: "pending"|"running"|"met"|"failed"; by?: string }
export interface ChecklistProps { items: Check[] }
export interface GoalCardProps { title: string; needs?: boolean; state?: RunState; stateLabel?: string; summary?: string; checks?: Check[]; jobs?: { agent: string; role?: Role; task: string; branch: string }[]; budget?: { used: number; max: number }; actions?: React.ReactNode }
export interface DiffViewProps { path: string; lines: { n?: number; t?: "+"|"-"; code?: string; html?: string; note?: { agent: string; role?: Role; text: string } }[] }
export interface ComposerChipProps { label: React.ReactNode; icon?: IconName; detail?: string; menu?: boolean; title?: string; disabled?: boolean; ariaLabel?: string; expanded?: boolean; onClick?: () => void }
export interface ComposerMenuProps { label: React.ReactNode; title: string; options: { id: string; label: string; note?: string; disabled?: boolean }[]; value: string; onChange: (id: string) => void; icon?: IconName; detail?: string; disabled?: boolean; align?: "left"|"right" }
export interface AgentPickerProps { agents: { id: string; name: string; avatar?: React.ReactNode; outside?: boolean }[]; value: string; onChange: (id: string) => void; spaceName?: string; disabled?: boolean }
export interface EffortPickerProps { options?: { id: string; name?: string }[]; value?: string; onChange: (id: string) => void; onOpen?: () => void; note?: string; disabled?: boolean }
export interface WorkContextProps { icon?: IconName; title?: string; children: React.ReactNode }
export interface UpdateCardProps { latest: string; phase?: "available"|"installing"|"waiting"|"restarting"|"failed"; progress?: number; floating?: boolean; onUpdate?: () => void; onSkip?: (() => void) | null }
export interface QuickRepliesProps { options: { label: string; onClick?: () => void }[] }
export interface TourHintProps { title: string; body: string; step: number; total: number; onNext?: () => void; onSkip?: () => void }
export interface SendButtonProps { onStop?: () => void; onClick?: () => void; type?: "button" | "submit"; disabled?: boolean; label?: string; title?: string; size?: number }
export interface MessageActionsProps { time?: React.ReactNode; align?: "start" | "end"; copyText?: string; onEdit?: () => void; onFork?: () => void; className?: string; style?: React.CSSProperties }
export interface QueuedMessageProps { children: React.ReactNode; onEdit?: () => void; onSteer?: () => void; steerLabel?: string; className?: string; style?: React.CSSProperties }
/** Quoted words. With `onRemove` a chip for the editor, else a few lines that a click opens. */
export interface QuoteProps { children: string; onRemove?: () => void; className?: string; style?: React.CSSProperties }
/** `size` is ready text such as "3 KB". With `src` the tile is that picture. Without `onOpen` it is not a button. */
export interface FileTileProps { name: string; size?: string; kind?: "file"|"image"|"folder"; src?: string; small?: boolean; onOpen?: () => void; onRemove?: () => void; onBroken?: () => void; children?: React.ReactNode; className?: string; style?: React.CSSProperties }
export interface ContextUsageSummary { context: string; contextShort: string; contextUsed: number | null; contextSize: number | null; contextPercent: number | null; freeContext: number | null; freeContextPercent: number | null; contextDetail?: string; cache: string; cachePercent: number | null; cacheDetail?: string; cachedTokens: number | null; uncachedTokens: number | null; outputTokens: number | null; totalTokens: number | null; tokens: string; counted: number | null; turns: number; contextKnown: boolean; cacheKnown: boolean; tokensKnown: boolean }
export interface ContextJobRow { id: string; title: string; agent: string; usage: ContextUsageSummary }
export interface ContextPopoverProps { usage?: ContextUsageSummary; jobs?: ContextJobRow[]; limit?: number | null; totalUsed?: number | null; defaultOpen?: boolean; className?: string; style?: React.CSSProperties }
