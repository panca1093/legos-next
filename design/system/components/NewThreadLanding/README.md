# NewThreadLanding

The page a new conversation starts on, instead of a form: a headline, the composer, three starter cards. It is shown whenever the user starts a thread (the "+" in the sidebar, a direct chat with an agent, "New session" on a space, repo or branch).

- Props: `subject` agent|repo|space, `eyebrow`, `title`, `sub`, `avatar`, `composer` (a `Composer`), `starters` `{label, sample, icon, onPick}` (up to three), `footer`.
- **The subject owns the page.** Starting with an agent shows the agent's character, name and engine ("Rhea · Claude Code", "What are we working on?"). Starting from a space or repo shows that space or repo (a tile, "Payments platform · repo", "What's next for payments-api?", base branch and worktrees in flight); the agent is only a menu in the composer.
- The composer's context row carries where the work runs (space or repo, branch: a new worktree by default, or an existing branch). Nothing else is asked first.
- Starters are samples of what to say; one click sends it. They follow the subject: think, plan, task for an agent; audit, fix, plan for a repo; summarize, think, plan for a space with no repo.
- Sending creates the session and opens it; the landing is never a step the user fills in.
