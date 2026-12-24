# Design

Two interfaces. The MCP tool contract serves a model that sees one image and some text per turn. The window serves the person who owns the session.

## Workflows
- Act by sight: `look`, then `click` with a mark number or with x,y from the image.
- Act by text: `find` or `read`, then use the returned ref; off-screen targets are scrolled into view.
- Several known steps: `batch`, which stops at the first failure and returns one final observation.
- Sign-in or verification: `handoff` start, the person works in the window and presses the control button to give it back.

## Tools
Twenty-one tools: `navigate look read find click hover drag scroll type press select answer tabs library wait evaluate inspect save settings handoff batch`.
- Places are given the same way everywhere: `ref`, or `x` and `y` in the latest image.
- Actions return what happened, an image and the element list. `show` reduces that to `text` or `brief`; the definitions cost about 3,700 tokens once.
- `batch` steps use the same names and arguments as the tools.

## Formats
- `settings` switches between desktop, tablet (820x1180) and phone (390x844), upright or sideways. Size, identification and input change together, and the page reloads when the device changes.
- On a tablet or phone a click is a tap and a drag is a swipe. Swipes reach the page but do not scroll it by themselves, so scrolling stays with `scroll`.
- In a window lower than the device, the page is as high as the window allows.
- Page zoom changes the size of the content only; positions in the image stay click positions.

## States
- Prompt open (dialog, file chooser, permission, sign-in box, certificate, option menu): described in the result and resolved with the single `answer` tool. A script dialog freezes the page, so only its text is returned.
- Page still loading after the cap: reported as such, never as finished.
- Person in control: every tool except `handoff` is refused, a running action stops, and requests are not recorded.
- Window closed by the person: its tabs are gone and the next call says so once; the one after opens the window again.
- Question left open when the person takes over: shown in the control rail with OK and Cancel.
- Human check: one in front of the whole page gets 12 seconds to pass by itself. If it stays, the reply says HUMAN CHECK, its controls carry no numbers, and `handoff` with `check` gives the window to the person until it is passed. The clearance is an ordinary cookie, so a profile remembers it and a private session does not.
- Stale ref: refused with the advice to look again; never guessed.

## Window
- One rail under the address bar answers the only question that matters here: who is driving. Yellow (`#FFE14D`, ink `#16171A`, contrast 13:1), the colour of the marks, means the AI; paper `#F4F3EF` means the person. It also carries the last action or the AI's request, and one button that switches control.
- While the AI drives, the page ignores the person's mouse and keyboard and the other controls are disabled, so nobody types into the other's work. `Take over` always works.
- Everything else is quiet: system font, 3 px corners, one line weight, no shadows. State is never shown by colour alone: the rail says it in words and sleeping tabs are italic with a tooltip.
- Shortcuts for the person: Ctrl+T, Ctrl+W, Ctrl+L, Ctrl+R, Alt+Left, Alt+Right.

## Accessibility
Element names come from the accessible name first (label, aria, alt), so a site with good accessibility is also easier for the model.

## Decisions
- Images are scaled by Browai to fit the strictest current vision limit (1568 px, 1568 tokens), so the model provider never resizes them and image pixels are the click coordinates. Browai converts them back to the page.
- Refs are never reused within a session, so an old number cannot hit a new element.
- Marks are black on yellow (`#FFE14D`, contrast above 15:1) with a dark outline, readable on light and dark pages.
- Errors say what to do next, because the reader is a model choosing its next call.
