// The commands: a button to copy each, and the ones of the visitor's system first.

const icon = (name) => `<svg aria-hidden="true"><use href="#${name}"/></svg>`;

function addCopyButton(command) {
  const button = document.createElement("button");
  const say = (name, text) => {
    button.innerHTML = icon(name);
    button.setAttribute("aria-label", text);
    button.title = text;
  };
  say("copy", "Copy the command");
  let back;
  button.type = "button";
  button.addEventListener("click", async () => {
    const code = command.querySelector("code");
    try {
      await navigator.clipboard.writeText(code.textContent);
      say("done", "Copied");
    } catch {
      getSelection().selectAllChildren(code);
      say("copy", "Selected. Press Ctrl+C");
    }
    clearTimeout(back);
    back = setTimeout(() => say("copy", "Copy the command"), 2000);
  });
  command.append(button);
}

document.querySelectorAll(".command").forEach(addCopyButton);
if (navigator.userAgent.includes("Windows")) {
  document.querySelector('[name="system"][value="windows"]').checked = true;
}
