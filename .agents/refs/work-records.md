# Work records: what do I write, and where?

## Where does it go?

| Place | Answers | Changes |
|---|---|---|
| `docs/architecture/<idea>.md` | Why, and which options are there? | During the brainstorm |
| `.agents/adr-docs/spec-<feature>.md` | What did we decide? | When a decision changes |
| `.agents/adr-docs/plan-<feature>.md` | Which steps, and how far are we? | While building |
| `docs/wiki/` | How does it work now, and what are our standards? | When a feature is finished |
| `.agents/refs/` | The same in short: how do I work here? | Rarely |

## Which ones do I need?

```
big idea:    architecture -> one or more (spec + plan) -> wiki
small work:  plan -> wiki, only if the way it works or a standard changed
```

## Rules

1. **A big idea starts in `architecture/`.** The page lists the specs that came out of it, and each of those specs links back.
2. **Smaller work needs no architecture page.** A feature with decisions gets a spec and a plan. A fix or clean-up without decisions gets only a plan.
3. **A decision lives in one place, the spec.** The architecture page keeps the options and links to the choice.
4. **A feature is done when the wiki is up to date,** in the same PR as the last step.
5. **The wiki describes only what is built.** Plans and ideas do not go there.
6. **No pages afterwards for the sake of the rule.** Features that are already built get no architecture page.

## Writing them

- **Names:** the feature in plain words, such as `spec-auto-memory.md`. No code numbers.
- **Start of a spec or plan:** status, start date and PR links.
- **Spec:** problem, decisions, behaviour, acceptance.
- **Plan:** steps, each with how to check it; results; what is left.
- **A follow-up PR** updates the same files.
- **The repo is public:** no private data.
- The wiki uses the [Open Knowledge Format](https://github.com/open-knowledge-format/open-knowledge-format/blob/main/SPEC.md): one topic per page, a header with at least `type`, normal relative links, and an `index.md` in each folder.

All features and their status: [adr-docs](../adr-docs/README.md).

## Until the move

The wiki has only the [standards](../../docs/wiki/standards/index.md) so far. Until [the move](../adr-docs/plan-work-records.md) is done, how the app works is still in `docs/v0.2.0/`; update it there. `docs/architecture/` starts with the first new big idea.
