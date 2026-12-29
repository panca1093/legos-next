# Plan: First teammate

Status: built and released in v0.3.0

Behaviour and decisions: [spec-onboarding.md](spec-onboarding.md)

Start from main with the isolated teammate prototype as the G4 visual reference. Keep Welcome and local or remote pairing. End at the existing standing agent chat. G5 conversation, memory and workspace changes are outside this branch.

1. Keep the agent identity on the existing implicit engine agent. Accept a name and lineup character, expose ACP models from the existing prompt-free test, and select a model through the chat API. Verify reuse, invalid inputs, and no space creation in daemon tests.
2. Replace the engine and space forms with the teammate preview, editable suggested name, character selection, engine preparation, sign-in and model picker. Verify the signed-in path, failure recovery and sign-in states without sending a prompt.
3. Open the chosen agent's standing chat, show the character consistently and support changing it in agent settings. Verify the landing chat, saved identity, model and empty workspace via fakeengine.
4. Run isolated verification, capture both themes alongside the prototype, run UI audits and daemon and web checks. Rebase on main before publishing the draft PR.

## Differences from the original G4 reference

The reviewed prototype combines identity and model selection. Readiness appears in place with Start together instead of a separate Ready screen. Character choice is available at setup. Retain the existing engine-backed identity, permission model and shared CLI login. Confirm these presentation changes in the review before changing the ADR.

## Built

### Create your first agent, Connect a model, Ready (old row G4)

**Status:** built and released in v0.3.0 ([#51](https://github.com/panca1093/legos-next/pull/51))

**Merged ([#51](https://github.com/panca1093/legos-next/pull/51)).** D26, D32, D34, D36, spec §1–§2. Welcome pairs locally on desktop. Browser and remote clients use a code or device approval. One screen combines name, character, engine, sign-in and model. Start saves the teammate and model together and opens chat without creating a space. Additional devices skip first-agent setup. `e2e/g4-ui.mjs`

- **Depends on:** G2, G3; prototype v0.3.0 (done)
- **Verify:** Spec §1 and §2 acceptance; light and dark screenshots
