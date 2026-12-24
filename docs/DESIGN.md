# Design

The interface is the MCP tool contract. Its user is a model that sees one image and some text per turn.

## Workflows
- Act by sight: `look`, then `click` with a mark number or with x,y from the image.
- Act by text: `find` or `read`, then use the returned ref; off-screen targets are scrolled into view.
- Several known steps: `batch`, which stops at the first failure and returns one final observation.
- Sign-in or verification: `handoff` start, the person works in the window, `handoff` end.

## States
- Dialog open: the page is frozen, so only the dialog text is returned and only `dialog` is accepted.
- File chooser open: reported until `upload` answers it.
- Page still loading after the cap: reported as such, never as finished.
- Person in control: every tool except `handoff` is refused.
- Stale ref: refused with the advice to look again; never guessed.

## Accessibility
Element names come from the accessible name first (label, aria, alt), so a site with good accessibility is also easier for the model.

## Decisions
- Default view is 1280x800 at scale 1. It is within the image limits of current vision models, so the image is not resized and image pixels equal click coordinates. Larger views are refused if they break that.
- Refs are never reused within a session, so an old number cannot hit a new element.
- Marks are black on yellow (`#FFE14D`, contrast above 15:1) with a dark outline, readable on light and dark pages.
- Errors say what to do next, because the reader is a model choosing its next call.
