# Design

Two interfaces. The MCP tool contract serves a model that sees one image and some text per turn. The window serves the person who owns the session.

## Workflows
- Act by sight: `look`, then `click` with a mark number or with x,y from the image.
- Act by text: `find` or `read`, then use the returned ref; off-screen targets are scrolled into view.
- Act by name: `click` with the words on a button, `type` with the name of a field. No `look` is needed before. What is not there yet is waited for up to 5 seconds, and when several things have that name they are listed with their refs instead of one being guessed.
- From a terminal: `browai ctl open <address>` opens a window that stays, `browai ctl click Send` and every other tool drive it, `browai ctl close` ends it.
- Several known steps: `batch`, which stops at the first failure and returns one final observation.
- Sign-in or verification: `handoff` start, the person works in the window and presses the control button to give it back.
- Saved sign-in: where the person allowed it for the site, `sign_in` enters the name and the password and sends them, also when a site asks for them one after the other. `look` mentions it when a sign-in form is there.

## Tools
Twenty-four tools: `navigate look read find click hover drag mouse scroll type press select answer tabs library wait watch evaluate inspect save settings sign_in handoff batch`.
- Places are given the same way everywhere: `name`, `ref`, or `x` and `y` in the latest image.
- `look` with `whole` shows the page from top to bottom in pieces of readable size, up to 32,000 px; `save` with `jpeg` writes it to one file. `look` with `on` shows up to four devices side by side in one image, each at the same scale, by changing the size only: what a site sends to a real phone needs `settings` with `device`. Afterwards the page is where it was, and positions still belong to the last normal image.
- `evaluate` takes `seconds`, up to 600; 30 are normal.
- Actions return what happened, an image and the element list. `show` reduces that to `text` or `brief`; the definitions cost about 3,700 tokens once.
- `mouse` moves, presses and releases one step at a time. The button stays down between calls, so the AI can look in between; other pointing actions are refused until it is released, and it is released when the person takes over.
- `batch` steps use the same names and arguments as the tools.
- `navigate` says "opened" only when that page arrived. If the page before took its place at the same moment, or the connection was dropped, it tries once more and then says what is in front. A site gets 25 seconds to answer.
- Every element in a list can be told apart: one without words is named after where it leads or what its makers call it, and equal ones, such as six "Add to cart", say what they are for.

## Live vision
- Every reply says where one is (the dialog in front, the section), what plays and how far it is, and what changed since the last view: what, where in the image, when, and the likely cause. The cause is a conclusion from timing, so it says "after", and "by itself" when nothing known came before.
- `watch` looks for up to 30 seconds or until a change, calm or a text, and returns up to six moments as one image, with violet frames around what changed.
- Texts that keep changing in one place, such as captions and counters, are one line with their versions.
- `inspect` with `timeline` tells the story of the page: actions, requests, changes, in order.
- Field values are never part of this, and nothing from the time the person drives is.
- `inspect` with `audit` is the page check of the developer bar as text, with refs for the elements. `navigate` with `hard_reload` loads the page without stored files.

## Settings
- `settings` without a field lists everything that is set. A change is for every site until the browser closes, for every site always, or for the site of the page (`for`: `now`, `always`, `site`). A site's own setting goes first, then `now`, then `always`.
- Per site: zoom, smallest text, images, JavaScript, videos that start by themselves, own CSS, blocked hosts, and permissions refused without asking. A blocked host still opens when visited itself. `ads` stands for a short built-in list of advertising and tracking hosts, not for a full blocking list.
- For the whole browser: format, dark, languages, identification, tracking protection, tabs kept awake, and the pace of the cursor.
- `camera` puts a picture or a film in the place of the camera until the browser closes. The page gets it in the size it asks for, held as the picture is, and silence for sound. Pages of this computer get it; for other sites the person has a switch in the settings of the site, and the reply says so.
- The proxy is on the command line only (`--proxy`): where traffic goes is the person's decision.

## Formats
- Pages are shown as on the desktop, which follows the window, or on a real phone, foldable or tablet. A device brings its size, its identification and touch. It can be turned, and a foldable opened. The page reloads only when its identification changes.
- `settings` takes a device by name, or `phone` (iPhone 17e, 390x844), `foldable` (iPhone Duo) and `tablet` (iPad, 820x1180). A wrong name is answered with all names.
- A page always has the true width and height of its device. Where the window has no room it is shown smaller, and the reply and the developer bar say at how many percent. The person can have it in full size and cut off below instead.
- On a tablet or phone a click is a tap and a drag is a swipe. A swipe scrolls with momentum, as a finger does; `scroll` still goes the exact way.
- Not imitated: how many real pixels a device has per page pixel, the bars of its browser, and its engine. Android phones run Chrome, so their pages have to be checked there as well.
- A size is taken over only when it is measured in real browsers or comes from the maker, or, for the Galaxy Tabs, when published references agree. Devices whose sources disagree are left out, such as the Galaxy Z Flip and the Galaxy Tab S9. Devices with the same page size are one entry.

| Sizes of | Source |
|---|---|
| iPhone Duo | webkit.org/blog/18486 (WebKit, page sizes in Safari) |
| Other iPhones and iPads | Apple's specifications, checked by viewport.al/guides |
| Galaxy S, A and Z Fold7, Pixel 8, 9 and 9 Pro Fold, Redmi, Moto | deviceatlas.com/blog/viewport-resolution-diagonal-screen-size-and-dpi-most-popular-smartphones (measured) |
| Pixel 10 and Pro | device list of Chrome DevTools, device profiles of Playwright |
| Galaxy Tab | gs.statcounter.com for 800x1280; viewport.al and 1440px.com for the large ones |

- Page zoom changes the size of the content only, and enlarges a device as a whole; positions in the image stay click positions.

## States
- Prompt open (dialog, file chooser, permission, sign-in box, certificate, option menu): described in the result and resolved with the single `answer` tool. A script dialog freezes the page, so only its text is returned.
- Page still loading after the cap: reported as such, never as finished. A request that stays open all the time does not count, and a new page on which nothing can be used yet gets a second look.
- Person in control: every tool except `handoff` is refused, a running action stops, and requests are not recorded.
- AI needs the person: the window comes to the front, its name in the lists of the desktop starts with "The AI needs you", and a notice names the site. The notice stays until the person comes; a click on it opens the window. A desktop in Do Not Disturb keeps it back.
- Window closed by the person: its tabs are gone and the next call says so once; the one after opens the window again.
- Page crashed: loaded again once and reported, because typed text is lost. If it crashes again within a minute it is left alone until someone reloads it.
- Page does not answer: after 6 seconds a card names the site and offers `Keep waiting` and `Load again`; the AI gets the same as an error and can `answer`, or `navigate` elsewhere in the same tab. Waiting asks again after 20 seconds. The card goes by itself when the page answers.
- Address that does not open: an error with the reason, never "opened".
- Question left open when the person takes over: its card stays over the page and gets its buttons. Given back unanswered, it is the AI's again.
- Human check: named in every reply while it is open. Cloudflare's full page is known by the header the site answers with, others by what they show; one that covers the page counts as in front of it. One in front of the whole page gets 12 seconds to pass by itself. If it stays, the reply says HUMAN CHECK, its controls carry no numbers, and `handoff` with `check` gives the window to the person until it is passed. The clearance is an ordinary cookie, so a profile remembers it and a private session does not.
- Human check with standing permission: the window comes to the person at once, with a notification, and the action continues when the check is passed. If nobody touches the browser in about half a minute, the AI gets control back and goes on elsewhere; the same page is not brought a second time.
- Stale ref: refused with the advice to look again; never guessed.

## Window
The layout takes its ideas from Zen Browser: vertical tabs, one calm frame around the page, spaces, compact mode and an address field that floats over the page. Only ideas were taken; no code, icons or artwork.
- The page is a card with round corners (9 px) on one quiet surface that also carries the sidebar. While the AI drives, the page has a violet ring of 3 px; in a split view only the page it uses. The place of the ring is always kept free, so the page keeps its size when control changes.
- The bar over the page answers three questions in two lines: who is driving, what happens now, and what the person can do. It stays visible in compact mode and in full screen. Without an AI it only appears for a message and leaves after 8 seconds.
- While the AI drives, the page ignores the person's mouse and keyboard and the other controls are disabled, so nobody types into the other's work. Trying it shows the way out in the bar and highlights `Take over`, which always works, as does Escape.

| The bar | First line | Second line |
|---|---|---|
| A step is running | AI is driving | the step with its target ("Clicking "Sign in""); a ring turns around the face |
| Between steps | AI is driving | the last step, then "thinking 5 s", after a minute "no new step for 2 min"; nothing moves |
| A step failed | AI is driving | "Did not work: ..." |
| The person tried the page | AI is driving | "Take over first to use the page yourself", for 2.6 s |
| The person drives | You are driving | that the AI waits |
| The AI asks for something | The AI needs you | nothing; the request stands below as a message, and the bar has a violet outline |


- A request of the AI is a message to read, not a status line. It starts where the title does and uses the width under it, in lines of at most 68 characters with a height of 1.3. The first sentence says what to do (15 px, ink); the explanation or the steps follow (14 px, quiet). It is never cut: a reason of more than 500 characters goes back to the AI to be said shorter. Line breaks stay, and the text can be selected, for a code or an address.
- Motion in the bar means that the browser is carrying out a step, nothing else. With the desktop's animations off the ring stands still.
- The clock button lists the last 50 steps with their time, newest first, and why one did not work or was cut off. The person can read it at any time.
- The first line comes from Browai only. Names from pages and texts from the AI are in the second line, as plain text.
- Steps are told in everyday words: a field, a list, a part of the page. The terms of the accessibility standard and coordinates are for the AI only.
- The AI has a cursor of its own over the page: the pointer with the face from the logo, with a white edge, and a violet tag that says what it does (clicking "Add to cart"). It glides in 160 to 520 ms, starting and ending gently, frames the element it is about to use, and draws a ring while it presses. The frame closes in from 12 px in 200 ms and goes with the end of the action, the tag 1.6 s later. It is drawn on the window, so pages and captures never contain it. With the desktop's animations off, in a hidden browser, or with `settings` `cursor: fast`, it jumps along in 80 ms.
- The cursor is alive, and each movement says something. It goes in a slight arc (a tenth of the way, 34 px at most) and leans into it, the antenna swings behind, the eyes look ahead. It squashes and blinks when it presses, nods with letters and notches of the wheel, moves its eyes along lines while it reads, and shakes its head with the mouth turned down when something did not work. While the AI thinks it blinks or looks around every 3 to 5 s; after about 90 s without an action it closes its eyes until the next one. Springs move it (`src/shell/driving/life.rs`), and nothing is drawn while it is still. The arc is only drawn: the page gets the straight way, because the life is for the person and not meant to look like one to a website. What is dragged is shown where it is.
- The window draws its own frame, as calm as the rest: round corners (12 px), no title bar. Close, hide and enlarge are three grey dots of 14 px at the top left, which react within 24 px and all show their signs when one is pointed at or focused. They work while the AI drives, because the window is the person's. They have no colours of their own: violet is for the AI, and the traffic lights are Apple's.
- Every part of the window without a use for the mouse moves it, a double click there enlarges it, and the edges resize it. Where the desktop arranges windows itself, the frame has square corners and leaves edges to it.
- Hide minimizes the window. Hyprland has no such thing; there the window goes to the scratchpad, and the AI can go on working in it.
- Sidebar (244 px), top to bottom: the dots, compact mode, back, forward, reload; address and bookmark star; pinned tabs as an icon grid that is the same in every space; the space's name with its menu; its tabs; New tab; spaces, once there are two; desktop, tablet and phone format, and turning the device on its side; settings.
- Right click or the menu key on a tab: pin, show next to this page, move to another space, close. Middle click closes.
- The name of a space is typed where it stands: Enter keeps it, Escape drops it. The sidebar stays out while a menu or this field is open.
- A tab in the background whose page waits for an answer has a question mark. A tab that uses the camera, the microphone or the screen has a record button that ends this use.
- The address palette opens addresses, searches, and offers open tabs, bookmarks and visited pages. Only the person sees that history.
- Compact mode hides the sidebar. It slides over the page in 150 ms while the pointer is at the left edge, where a thin handle (3 x 44 px) shows that something is there. A window narrower than 680 px does this by itself. Ctrl+Alt+C then slides it out with the keyboard in it, and Escape sends it back.
- Everything in the window fits from 420 x 360 px on. Settings go into fewer columns, a control goes below its name, and the bars leave out words before buttons.
- A format wider than the window makes the window wider, as far as the screen allows. If it does not, the page takes the room there is and the AI is told the width it really has.
- A hidden browser opens this window only for a `handoff` and closes it when control returns.
- State is never shown by colour alone: sleeping tabs are italic, unencrypted pages say "not secure", muted and playing tabs carry a button. Everything floating, menus too, has a 2 px ink outline instead of a shadow; help at the pointer is ink with light words of 13 px, and after a click it stays away from what has just opened. System font, no gradients.
- An empty field says what goes into it until something is typed, also while it has the keyboard.
- Outlines that show where the keyboard is appear with the first key and go with the next click, so they are there for those who need them. A field shows its own as soon as it is ready for words.
- Parts that belong together react together: pointing at a tab shows its close button, pointing at one dot shows the signs of all three.

| Token | Light | Dark |
|---|---|---|
| surface | `#E9EAF0` | `#191A23` |
| raised (active tab, palette) | `#FFFFFF` | `#2F313D` |
| ink | `#191A23` | `#F1F1F6` |
| quiet text | `#535A66` | `#A9AEBB` |
| line | `#C5C8D4` | `#434655` |
| AI, with white on it | `#5B2DF5` | `#6C45FF` |

Dark follows the desktop, also when it changes, unless the person chose light or dark in the settings, or for one run `settings` with `dark`. Window and pages always agree.

The person's settings (gear at the bottom of the sidebar, Ctrl+comma) are a sheet of 640 x 560 px over the window, which steps back behind it: what floats has the 2 px outline of ink, like the address palette. Six sections, one at a time: this site, all sites, browser, privacy, AI, developer. It opens at the site in front, because that is why people come.
- A row says what is set on the left, with a line of 13 px where the name is not enough, and has its control on the right. Rows that belong together share one quiet area.
- A choice works at once and is remembered; there is no save button. What needs the page to load again says so at the foot, with the button for it.
- What the engine or the start does not allow has no row, for example voice and video calls on an engine built without them.
- What cannot be undone asks in its own button ("Forget history", then "Really forget?"), without a second window.
- The sheet closes with Escape, Ctrl+comma, its button or a click beside it. Other shortcuts wait while it is open. While the AI drives it is closed and cannot be opened.
- The controls use ink, never violet: they are the person's. Between the possibilities of one choice the arrow keys move.

### Questions of pages
Dialogs, sign-in, untrusted certificates, permissions, files and lists: what a page asks lies over that page as a card of at most 420 px in its upper part, one at a time and in the order they came. A dialog goes first, because the page stands still until it is answered.
- The first line is Browai's and names the site ("example.org wants to know your location"). What the page says stands below it as plain text and scrolls when it is longer than a third of the page.
- Behind the card the page steps back, except for a permission, a sign-in to save and a passkey: there it goes on.
- Saving a sign-in is asked after the site took it, not before. The key beside the star enters a saved one and leaves sending it to the person. A passkey card always waits a moment before it can be accepted, because the page chose when it appears.
- The filled button is the usual answer. Where something is allowed or lost ("Allow", "Open anyway", "Leave"), the filled one is the careful answer, and the other works only after half a second, because a page chooses the moment of its question and could have the person's click land there. Escape is always the careful answer.
- "Never on this site" is remembered with the settings of the site and can be taken back there. A site asks for a certificate again each time it was refused.
- After a wrong password the name stays, and the keyboard is in the password.
- A tab with entered text asks before it closes, also in the background. Closing the window asks every page first; one "Stay" keeps the whole window, and closing it a second time does not ask again. A page that asks without end can still be closed.
- While the AI drives, the card has no buttons and says that the AI answers. What the person is asked and answers is not told to the AI.

### Place on the desktop
- A link of another program opens as a tab of the window that is there, in the place of an empty tab if there is one, and the window comes to the front. While an AI is connected the window takes none; the link opens in a private window that says why it is private.
- Browai becomes the default browser only by the person's click. The button then says "In use"; giving it up is done in the other browser, as everywhere.
- Spelling is marked while the person writes. The AI's pictures stay without the marks.

### The card of widths and devices
- It opens from the name of the device in the sidebar, which stands above the format buttons while a device is used, and from the size in the developer bar. The button of a format brings back the phone or tablet the person used last; clicked again it opens the card.
- Four groups: widths without a device, phones, foldables, tablets. What is sold now comes first. Each device has its outline in scale, so sizes can be compared; a foldable is drawn closed and open.
- The groups are at the lower edge, because the card grows upwards and they must stay under the pointer. Left and right change the group, up and down the device, Tab reaches the switch.

### For people who build websites
A bar of one line below the page, 40 px high: the size of the page, how long it took to load with how many requests, the problems, `Check page`, `Inspect`, and reload without stored files. It is there on pages of this computer, because that is where websites are made; the settings and Ctrl+Shift+D show it always or never.
- The size, in the pixels of the page, is a button that opens the card of widths and devices. The handle at the side of the page does the same by pulling, and pulled to the edge the page follows the window again.
- `3 problems` is filled with ink while there are any, and opens the list of script errors and failed requests. `Check page` looks for these and for sideways overflow, broken images, missing names, contrast below 4.5:1 (large text 3:1) and targets below 24 px, at 360 px, which most phones have, at 820 px, at the width of the device in use and at that of the window, without loading the page again. A click on an entry scrolls to the element and frames it.
- Errors are the page's own words. The list says what is wrong and where, never how to fix it, and can be copied.
- In a narrow window the words about loading give way first, then the height of the page; the buttons never do.
- The web inspector of the engine opens between the page and the bar, so it covers neither and the page keeps its width. The handle above it changes its height; at least 200 px stay for it. One button moves it into a window of its own and back, and the choice is remembered. The list and the inspector take turns in the same place. Each tab keeps its own inspector.
- The inspector wears the look of the window: its colours in light and dark, sections as words with the open one raised, text of 12 px, grey icons, ink for what is chosen. Nothing in it is violet, because it belongs to the person. Colours that mean something stay: those of code, and of margin, border, padding and content.
- While the AI drives, the inspector can be read but not used.

An empty tab shows the logo, and its entry in the sidebar the small mark. It belongs to the window, not to a site, so it is dark when the window is. The hint about Ctrl+L is only there while the person drives.

| Shortcut | Does |
|---|---|
| Escape, while the AI drives | take over |
| Ctrl+T, Ctrl+W, Ctrl+Shift+T | new tab, close, open again |
| Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+1 to 9 | next tab, previous, by place |
| Ctrl+L, Alt+Left, Alt+Right, Ctrl+R | address, back, forward, reload |
| Ctrl+F, Ctrl+P, Ctrl+D | find, print, bookmark |
| Ctrl+Plus, Ctrl+Minus, Ctrl+0 | zoom |
| Ctrl+Alt+C, Ctrl+Shift+M, Ctrl+M | compact mode, phone format, mute |
| F6, Shift+F6 | next and previous part of the window: page, sidebar, bars, inspector |
| Ctrl+comma | settings |
| F11 | the whole screen, with the sidebar behind the left edge |
| F12, Ctrl+Shift+I | open or close the inspector |
| Ctrl+Shift+R, Ctrl+Shift+D | reload without stored files, show or hide the developer bar |

## Brand
The logo is a mouse pointer with a face and an antenna: a browser with someone at the pointer. `brand/mark.svg` and `brand/wordmark.svg` are the sources; `brand/build.py` makes every other file from them, so shapes are never edited twice.

| Colour | Value | For |
|---|---|---|
| Ink | `#191A23` | the mark, the letters BROW, text, dark surfaces |
| Violet | `#5B2DF5` | the AI, and only the AI |
| Light violet | `#6C45FF`, in the logo on dark `#8F73FF` | the same on ink, where the violet is too dark (2.6:1) |
| White | `#FFFFFF` | the face, pages, text on violet |
| Slate | `#707883` | the word "browser" and its lines; for text only the quiet colours of the window |

- Violet means the AI: the letters AI, its face in the bar, the ring around the page it drives, its cursor and tag, the marks in its images. Buttons, links and selections of the person are never violet.
- Text keeps at least 4.5:1: white on violet 6.7:1, on light violet 5.3:1, quiet text 5.8:1 or more. Violet around ink keeps 3:1.
- No gradients, shadows or other tints of the logo. On dark ground use `logo-dark.svg`; on pictures and unknown ground `app-icon.svg` or `favicon.svg`, which bring their own edge.
- Room around the logo: at least the diameter of the antenna's ball. The full logo is at least 120 px wide; below that only the mark. Below 32 px use `favicon.svg`, which has larger eyes and no smile.

| File | For |
|---|---|
| `logo.svg`, `logo-dark.svg` | documents and websites, on light and dark ground |
| `app-icon.svg` | launcher and dock |
| `favicon.svg`, `favicon.ico`, `favicon.png` | websites, tabs, MCP clients that show icons |
| `cursor.png`, `logo.png` | built into the program; the cursor in parts that move against each other |

### Website
`site/` follows the same rules, because a visitor should recognise the window when it opens.

- The headline has two voices: what the AI does stands left in violet, what the person does right in ink. Violet has no other use there; buttons and links are ink. On dark ground violet text is `#A08AFF` (6.2:1 or more).
- Mona Sans, wide in headlines as the letters of the logo, and Martian Mono for commands. Both come from the site itself, and nothing is loaded from others.
- The window below the headline is a model that works: the AI fills in a form, then hands over, and the visitor can take over at any moment. It says that it is a model. Pictures further down are taken from Browai.
- It claims only what was tried, and names what was not. Everything readable is there without scripts, and with reduced motion the AI waits for the visitor.

## Accessibility
Element names come from the accessible name first (label, aria, alt), so a site with good accessibility is also easier for the model.

## Decisions
- Images are scaled by Browai to fit the strictest current vision limit (1568 px, 1568 tokens), so the model provider never resizes them and image pixels are the click coordinates. Browai converts them back to the page.
- Refs are never reused within a session, so an old number cannot hit a new element.
- Marks are white on the violet of the logo (6.7:1). Their frames lie just outside the element and have a white edge, so they show on every page and cover no letters.
- Errors say what to do next, because the reader is a model choosing its next call.
