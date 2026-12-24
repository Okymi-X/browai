# Design

Two interfaces. The MCP tool contract serves a model that sees one image and some text per turn. The window serves the person who owns the session.

## Workflows
- Act by sight: `look`, then `click` with a mark number or with x,y from the image.
- Act by text: `find` or `read`, then use the returned ref; off-screen targets are scrolled into view.
- Several known steps: `batch`, which stops at the first failure and returns one final observation.
- Sign-in or verification: `handoff` start, the person works in the window and presses the control button to give it back.

## States
- Prompt open (dialog, file chooser, permission, sign-in box, certificate, option menu): described in the result and resolved with the single `answer` tool. A script dialog freezes the page, so only its text is returned.
- Page still loading after the cap: reported as such, never as finished.
- Person in control: every tool except `handoff` is refused.
- Stale ref: refused with the advice to look again; never guessed.

## Accessibility
Element names come from the accessible name first (label, aria, alt), so a site with good accessibility is also easier for the model.

## Decisions
- Images are scaled by Browai to fit the strictest current vision limit (1568 px, 1568 tokens), so the model provider never resizes them and image pixels are the click coordinates. Browai converts them back to the page.
- Refs are never reused within a session, so an old number cannot hit a new element.
- Marks are black on yellow (`#FFE14D`, contrast above 15:1) with a dark outline, readable on light and dark pages.
- Errors say what to do next, because the reader is a model choosing its next call.
