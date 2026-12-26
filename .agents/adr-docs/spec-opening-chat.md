# Spec: Opening chat

## Changes in v0.3.0

These win over the baseline.

| # | Topic | Decision | Paperclip reference | Why for Legos | Changes |
|---|---|---|---|---|---|
| D27 | One agent, suggests more | The chat runs on that one agent. It does not hand work to other engines on its own; when a separate agent would help, it **suggests** creating one and the user decides | First agent is a "chief of staff"; hiring goes through proposals and approvals | Keeps the first experience simple and predictable; more agents stay opt-in | D21 handoff stays as an explicit offer in later chats |
| D28 | Opening chat | A fixed greeting (no model call) and a fixed card with three choices: *Interview me and propose a plan*, *I have a task in mind* (free text), *What can Legos do?* Talk turns into work only through **suggest → accept**: accepting a proposal creates the goal; chatting or answering questions creates nothing | `greeting.md`, `opening-question.json`, `ONBOARDING_CHAT_DIRECTIVE`; `suggest_tasks` creates tasks atomically on acceptance | The user always knows what was agreed; no surprise goals or spend | Extends §3.1 and §3.2 of the v0.2.0 spec |
| D37 | Opening chat, user onboarding | The agent introduces itself, asks what to call the user, then offers three entries: *Plan with me* (an interview that ends in a **plan**: 2–4 ordered goals; Accept starts the first, the rest wait for *Continue plan*), *Got a task in mind?* (one goal, or a free **brainstorm** that proposes nothing until asked) and *Show me around* (a short studio tour with step hints on the rail, sidebar, Needs you and composer). A user who already has work sees *Your work* (needs you, plan progress, running goals, each with Go to studio; New task; Plan something new) instead of the three entries. Only cards create or run anything; quick replies are shortcuts for typing | D28's fixed three choices | The user learns who the agent is and how to work with it before choosing; entries differ by what they produce; returning users land on their work, not on a menu | Revises D28's three choices (owner, 2026-12-10); adds the plan as a group of goals and the user's preferred name to the user's state on the node |

### 5. Opening chat (D27, D28, D37)

- When the chat first opens, the daemon posts a fixed introduction as the agent (who it is, that it turns wants into goals, runs them and stops when it needs you, and that nothing starts until a plan is accepted) and asks what to call the user, prefilled from the sign-in. The name is kept in the user's state on the node and used from then on. No model call.
- Then a fixed card with three entries:
  - *Plan with me* — "What do you want to orchestrate? I'll break it into goals." The agent asks focused questions, then proposes a **plan**: 2–4 ordered goals in one card. Accept creates all of them; the first starts, the rest wait for *Continue plan*.
  - *Got a task in mind?* — "Tell me, or just brainstorm with me first." A task is answered with one goal proposal. *Brainstorm* is free talk: the agent proposes nothing until the user asks (*Propose a goal from this*).
  - *Show me around* — a short studio tour: a hint per step on the rail, the sidebar (agents, spaces and their sessions), Needs you and the composer, with *Next* and *Skip*; it can be replayed from the home chat (owner, 2026-12-26: not from the account menu).
- Typing instead of choosing closes the card and is answered as a task.
- **Your work:** once the user has goals, the three entries are replaced by a *Your work* card: what needs the user, plans with their progress (*Continue plan*), running goals, each with *Go to studio* to where it lives, then *New task* and *Plan something new*. Returning to the chat greets the user by name with the same card. *Show me around* stays as a quick reply.
- **Suggest → accept:** a proposal is a card (title, outcome, scope, what done looks like). Accept creates the goal and its space through the existing goal flow; Revise asks for a reason; nothing is created before Accept.
- **More agents:** when the agent judges a separate agent would help, it proposes one in a card (purpose, engine, model). Accept creates a custom agent (v0.2.0 D20 layer); declining creates nothing. The agent never delegates to another engine without such an acceptance.
- **After accept:** the opening chat stays the agent's home chat and the goal reports back in it: an event when work starts (worktree or space), an approval card when a command needs one (per the chat's access level), an event per check and review, and a result card when the goal ends (pull request for code, draft for a document) with its done-when list ticked. Legos never merges.
- **Next options:** every agent turn that ends a step offers two to four next options as quick replies above the composer (after start: *Watch it in the studio*, *What happens next?*, *Plan another goal*; when done: *What did this cost?*, *Plan another goal*, *Go to the studio*). They are shortcuts for typing: they never accept a proposal or approval on their own and never repeat a card's buttons. *Plan another goal* shows the *Your work* card. A question already answered (*What did this cost?*, *What happens next?*, *Why is this needed?*) is not offered again.
- **Into the studio:** leaving the opening chat opens the studio on what was created: the goal's space in the sidebar and the goal's own session open, the goal running there, and any agent that was added.

**Acceptance**

- The introduction, the name question and the entry card appear within 1 s of opening the chat, with zero tokens recorded.
- Accepting a plan creates its goals once and starts only the first.
- A brainstorm of any length creates nothing until a proposal is accepted.
- A user with goals sees *Your work*, not the three entries, and every row's *Go to studio* opens where that work lives.
- Ten turns of chat without accepting a proposal create no goal, space, issue or agent.
- Accepting one proposal creates exactly one goal, even if the accept is clicked twice.
- After a proposal is accepted, the chat shows the goal's progress through to a result card without the user leaving it, and each step-ending turn offers next options.
- Leaving the chat after accepting opens the studio with that goal's session open in its space.
