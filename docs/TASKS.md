# Tasks

## T-001 Browser process and CDP transport
- Status: todo
- Type: feat
- Branch: -
- Depends: -
- Acceptance: a test starts a real browser over a private pipe, reads its version and shuts it down; policy rules for addresses, uploads and file names are unit tested
- Verification: -

## T-002 Perception: tabs, marks, screenshots, reading and search
- Status: todo
- Type: feat
- Branch: -
- Depends: T-001
- Acceptance: on the fixture site, marks cover shadow DOM and cross-origin frames, exclude covered elements, and refs stay stable between looks
- Verification: -

## T-003 Input, dialogs, files, tabs, emulation and handover
- Status: todo
- Type: feat
- Branch: -
- Depends: T-002
- Acceptance: fixture tests pass for click, typing, select, drag, dialog, popup, upload, download and refused actions during handover
- Verification: -

## T-004 MCP server, batch tool and command line
- Status: todo
- Type: feat
- Branch: -
- Depends: T-003
- Acceptance: an end-to-end test drives the built binary over stdio and receives text and image observations
- Verification: -

## T-005 Measure and reduce memory
- Status: todo
- Type: perf
- Branch: -
- Depends: T-004
- Acceptance: Browai process under 20 MB resident; browser memory with and without the lean settings recorded; idle tabs sleep and wake with their address and scroll position
- Verification: -
