// Finds the fields of a sign-in, tells the browser what the person sent with them, and
// fills them in. Runs before agent.js in the same isolated world. Only pages themselves
// take part, not the frames in them, so that no frame can pass for the site around it.
const browaiSignIn = ({ walk, isShown, announce, notify }) => {
  const fields = browaiSignInFields({ walk, isShown });
  if (window === window.top) browaiSignInWatch({ fields, notify });
  return browaiSignInFill({ fields, announce, isTop: window === window.top });
};

// Which field is for what.
const browaiSignInFields = ({ walk, isShown }) => {
  const isUsable = (field) => isShown(field) && !field.disabled && !field.readOnly;
  const inputs = () => [...walk(document)].filter((element) => element.tagName === "INPUT");
  const passwords = () => inputs().filter((field) => field.type === "password" && isUsable(field));
  const hints = (field) => field.getAttribute("autocomplete") || "";

  // The new password where one is changed, else the one there is.
  function passwordIn(all) {
    const fresh = all.find((field) => /new-password/.test(hints(field)));
    const twice = all.length > 1 && all.at(-1).value === all.at(-2).value ? all.at(-1) : null;
    return fresh || twice || all[0];
  }

  const names = browaiSignInNames({ inputs, isUsable, hints });
  return { inputs, passwords, passwordIn, isUsable, ...names };
};

const browaiSignInNames = ({ inputs, isUsable, hints }) => {
  const NAMES = new Set(["text", "email", "tel", ""]);

  // The field for the name: the one that says so, or the last one before the password.
  // Sites that ask in two steps keep the name in a field nobody sees.
  function nameFor(password) {
    const all = inputs().filter((field) => field.type !== "password" && field.form === password.form);
    const named = all.filter((field) => /username|email/.test(hints(field)));
    const before = all.filter((field) => NAMES.has(field.type) && isUsable(field)
      && field.compareDocumentPosition(password) & Node.DOCUMENT_POSITION_FOLLOWING);
    return named.find(isUsable) || before.at(-1) || named.find((field) => field.value)
      || all.find((field) => field.type === "email" && field.value) || null;
  }

  // The first of two steps: a name is asked for and nothing else yet.
  const nameAlone = () => inputs().find((field) => /username|email/.test(hints(field)) && isUsable(field))
    || inputs().find((field) => field.type === "email" && isUsable(field));

  return { nameFor, nameAlone };
};
};

// Notices when the person sends a sign-in they have typed.
const browaiSignInWatch = ({ fields, notify }) => {
  const { passwords, passwordIn, nameFor } = fields;
  let typed = false;

  function sent() {
    const password = typed && passwordIn(passwords().filter((field) => field.value));
    if (password) notify({ entered: { name: (nameFor(password)?.value || "").trim(), password: password.value } });
  }

  addEventListener("input", ({ isTrusted, target }) => { typed ||= isTrusted && target?.type === "password"; }, true);
  addEventListener("submit", sent, true);
  addEventListener("pagehide", sent, true);
  addEventListener("keydown", ({ key, target }) => { if (key === "Enter" && target?.tagName === "INPUT") sent(); }, true);
  addEventListener("click", ({ target }) => {
    if (target?.closest?.("button, input[type=submit], input[type=image], [role=button], a")) sent();
  }, true);
};

const browaiSignInFill = ({ fields, announce, isTop }) => {
  const { inputs, passwords, nameFor, nameAlone, isUsable } = fields;

  function put(field, value) {
    field.focus();
    field.value = value;
    announce(field);
  }

  return {
    // Whether something to sign in with is asked for here.
    signInForm: () => ({ password: isTop && passwords().length > 0, name: isTop && !!nameAlone() }),

    // Fills in what there is a field for, and leaves the keyboard in the last one.
    fillSignIn({ name, password }) {
      const secret = isTop && passwords()[0], first = isTop && (secret ? nameFor(secret) : nameAlone());
      if (!secret && !first) throw new Error("nothing asks for a name or a password here");
      if (first && isUsable(first)) put(first, name);
      if (secret) put(secret, password);
      return { password: !!secret };
    },

    // Takes a password away again that was filled in and is still there.
    emptyPasswords({ password }) {
      for (const field of inputs()) if (field.value === password) put(field, "");
      return true;
    },
  };
};

// Carries what the page asks of `navigator.credentials` to the browser, and the answer back.
const browaiPasskeys = ({ notify }) => {
  const ASKED = "browai-passkey-asked", ANSWERED = "browai-passkey-answered";
  let isFree = true;
  const answer = (detail) => document.dispatchEvent(new CustomEvent(ANSWERED, { detail: JSON.stringify(detail) }));

  if (window === window.top) document.addEventListener(ASKED, ({ detail }) => {
    const wish = JSON.parse(detail);
    // A page asks once by itself. After that the person has to have done something.
    if (!wish.cancel && !isFree && !navigator.userActivation?.isActive) {
      answer({ turn: wish.turn, error: "NotAllowedError", message: "A click is needed first." });
      return;
    }
    isFree = false;
    notify({ passkey: wish });
  });
  return { passkeyAnswer: (detail) => { answer(detail); return true; } };
};
