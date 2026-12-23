# Step 1: Understand

Goal: know what is asked, where it lands and what is unclear. No code yet.

1. Read the architecture page, if there is one, then the spec, the plan and the specs around it (`.agents/adr-docs/README.md`).
2. Read the code it touches, and every caller. Use `.agents/refs/directory-structure.md`.
3. Check what the documents claim against the code. Note each difference.
4. Interview the owner, at most a few questions at a time, only about:
   - what you could not find out yourself,
   - a bug you found,
   - something that goes against the new architecture.

   Each question: what you found and where, what it means for the user, the options, your recommendation.
5. A bug outside this work: report it. Do not repair it here unless the owner says so.

End with a short summary: what is asked, what is not part of it, what it touches, the riskiest assumption. Go on when the owner has answered; no separate approval is needed here.
