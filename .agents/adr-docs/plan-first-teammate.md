# Plan: First teammate

Behaviour and decisions: [spec-onboarding.md](spec-onboarding.md)

Start from main with the isolated teammate prototype as the G4 visual reference. Keep Welcome and local or remote pairing. End at the existing standing agent chat. G5 conversation, memory and workspace changes are outside this branch.

1. Keep the agent identity on the existing implicit engine agent. Accept a name and lineup character, expose ACP models from the existing prompt-free test, and select a model through the chat API. Verify reuse, invalid inputs, and no space creation in daemon tests.
2. Replace the engine and space forms with the teammate preview, editable suggested name, character selection, engine preparation, sign-in and model picker. Verify the signed-in path, failure recovery and sign-in states without sending a prompt.
3. Open the chosen agent's standing chat, show the character consistently and support changing it in agent settings. Verify the landing chat, saved identity, model and empty workspace via fakeengine.
4. Run isolated verification, capture both themes alongside the prototype, run UI audits and daemon and web checks. Rebase on main before publishing the draft PR.

## Differences from the original G4 reference

The reviewed prototype combines identity and model selection. Readiness appears in place with Start together instead of a separate Ready screen. Character choice is available at setup. Retain the existing engine-backed identity, permission model and shared CLI login. Confirm these presentation changes in review before changing the ADR.
