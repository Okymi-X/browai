# PRD

## Problem
AI agents that browse through page dumps or headless scrapers miss what a person sees and cannot do what a person does. Existing drivers also keep a large runtime (Node or Python) resident next to the browser.

## Users
- An AI model connected through MCP (Claude Code, Claude Desktop, any MCP client), with or without vision.
- The person who owns the session: watches the window, signs in, solves verification steps, takes over when asked.

## Scope
One Rust binary, `browai`, that owns a real Chromium-family browser and exposes it as MCP tools: see, read, find, act, manage tabs and files, debug, emulate, hand over to the person.

## Non-goals
- Writing a rendering engine. Chrome or Chromium does the rendering.
- Hiding automation, spoofing fingerprints or solving CAPTCHAs. The person handles verification through `handoff`.
- Shipping a model or an agent loop. The MCP client is the brain.

## Requirements
- R1 Vision: every action can return a screenshot whose pixels are the click coordinates, with numbered marks on interactive elements.
- R2 Reach: shadow DOM, nested and cross-origin frames, canvas, popups, native selects, dialogs, file choosers, downloads.
- R3 Real input: trusted mouse, wheel and keyboard events, including drag paths, holds and modifiers.
- R4 Text navigation: whole-page outline with refs, and search by text that also reaches off-screen elements.
- R5 Few round trips: several steps can run in one call and stop at the first failure.
- R6 Persistence: sign-ins survive restarts through a dedicated profile.
- R7 Handover: while the person has control, the AI can neither act nor observe.
- R8 Low memory: the Browai process stays under 20 MB resident; idle background tabs are put to sleep.

## Acceptance criteria
- An MCP client completes a flow covering R1 to R5 against the local fixture site in the automated tests.
- R7 is covered by a test that every other tool is refused during handover.
- R8 is measured from `/proc` and the numbers are recorded in `docs/TASKS.md`.

## Open questions
- Windows support: the private pipe transport is Unix only today.
