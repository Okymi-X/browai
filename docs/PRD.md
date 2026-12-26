# PRD

## Problem
AI agents that browse through page dumps or headless scrapers miss what a person sees and cannot do what a person does. Existing tools drive somebody else's browser from outside, with a large runtime (Node or Python) next to it.

## Users
- An AI model connected through MCP (Claude Code, Claude Desktop, any MCP client), with or without vision.
- The person who owns the session: watches the window, signs in, solves verification steps, takes over when asked.

## Scope
`browai`, a separate browser application written in Rust with its own window, tabs, address bar and profile. The page engine is WebKit, embedded in the process. AI control is built in and exposed as MCP tools: see, read, find, act, answer prompts, manage tabs and files, debug, hand over to the person.

## Non-goals
- Writing a rendering engine. WebKitGTK does the rendering.
- Driving Chrome or any other installed browser.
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
- R8 Low memory: the whole browser (all processes) uses less memory than Chrome on the same pages; idle background tabs are put to sleep.
- R9 Own application: a person can use the window as a normal browser, sees who has control, and can take over at any time.

- R10 Tabs that last: pinned tabs, named spaces, split view, reopening, history and bookmarks, for the AI and the person.
- R11 Formats: pages can be used as on a desktop or on a real phone, foldable or tablet by name, turned and unfolded, with touch and their true size.
- R12 Human checks: they are recognised, automatic ones are waited for, and the others go to the person with control returning by itself.
- R13 Live vision: the AI learns what changed on a page, where, when and why, and can watch it over time.
- R14 Settings: the AI can see and change how pages are shown and loaded, for every site or one, and they are remembered. The person has a panel of their own with these and with what only they decide: appearance, privacy, and what the AI may do.
- R15 Standing permission: the person can allow human checks to be brought to them without being asked each time. Passing them stays with the person, because the check is the site's to waive, not theirs.
- R16 Visible hands: a person watching the window sees where the AI points, what it is about to use and what it does, as it happens; the AI can hold and move the mouse step by step while looking.
- R17 Building websites: the person sees size, loading, errors and failed requests of a page they build, tries it at any width, inspects it, and has it checked for common faults; the AI can run the same check.
- R18 By name: what has words is used by its words, without a look before.
- R19 Terminal: a window that stays open can be driven from a terminal, without a network port.
- R20 Trying cameras: a site that needs a camera can be tried with a picture or a film, on this computer or where the person allows it.

## Acceptance criteria
- An MCP client completes a flow covering R1 to R5 against the local fixture site in the automated tests.
- R7 is covered by a test that every other tool is refused during handover.
- R8 is measured as proportional set size from `/proc` against Chrome on the same pages and recorded in `docs/ARCHITECTURE.md`. Status: met with the default settings, where idle tabs sleep. With every tab awake, and on pages with very large scripts, it uses more than Chromium.

## Open questions
- macOS: Browai runs on Linux and Windows. Its seam for engines is ready for the one of macOS, but nobody could try that without a Mac yet.
