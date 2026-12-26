# Security

## Report a fault

Please report it [in private](https://github.com/Okymi-X/browai/security/advisories/new), not as an issue. Say what you did, what happened and with which version (`browai --version`), if possible with a small page that shows it. You will get an answer within a week.

Only the newest release gets fixes.

## What Browai promises

A fault in one of these is a fault in security:

- **Pages do not command the AI.** What a website says reaches the AI between marks that the page cannot guess.
- **Nothing listens on the network.** The AI speaks to the program it started over stdio. `browai ctl` uses a socket or pipe that only the same user can open, and reaches only windows it opened itself.
- **Secrets stay secret.** Passwords, cookies and authorization headers are never in a reply. Saved sign-ins and passkeys are in the keyring of the system and are given only to the site they belong to.
- **The person decides.** Only a click of the person allows the camera, the microphone, the screen, a saved sign-in for the AI, or a passkey. `Escape` ends the AI's turn at once.
- **What the person does is theirs.** While they drive, the AI can neither act nor watch, and it never sees their history.
- **Files stay where they are.** Only web addresses open. Uploads come only from the folders that were allowed.

## What it does not do

- It does not solve or get around CAPTCHAs and other human checks. They are brought to the person.
- It does not hide that it is a program.
- It cannot judge what the AI wants. An AI that you let drive can press "Buy". Watch it where that matters, or ask it to hand over before such a step.
- On Windows, SmartScreen's check of visited addresses is off, because it would send each address to Microsoft.
