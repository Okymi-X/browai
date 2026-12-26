// The window on the page: a model of Browai in which the cursor of the AI works in a made-up
// shop. It has no recording. After each step the AI looks at what the page needs next, so the
// visitor can take over at any moment, change things, and give back.

const demo = document.getElementById("demo");
const part = (name) => demo.querySelector(`[data-${name}]`);
const [shop, page, pointer, tag, stay, turn] = ["shop", "page", "pointer", "tag", "stay", "turn"].map(part);
const call = document.querySelector("[data-call]");
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const STAY = { cabin: "Heron", who: "Ann Weaver", day: "14 June", nights: "2 nights" };
const REASON = "Please check the stay, then press Reserve yourself.";
const field = (name) => stay.elements[name];

// Each turn of the AI has a number. A step of an older turn finds that out and stops.
let turnNumber = 0;
let place = { x: 0, y: 0 };
let labelWidth = 0;
let reserved = false;

class TakenOver extends Error {}

function show(driver, who, doing) {
  demo.dataset.driver = driver;
  part("who").textContent = who;
  part("doing").textContent = doing;
  turn.textContent = driver === "ai" ? "Take over" : "Give back to AI";
}

const pause = (ms) => new Promise((done) => setTimeout(done, calm.matches ? ms / 3 : ms));

/** Waits, unless the visitor took over meanwhile. */
async function wait(mine, ms) {
  await pause(ms);
  if (mine !== turnNumber) throw new TakenOver();
}

/** Moves the cursor. Its label hangs to the right, or as far left as the page needs. */
function put(x, y) {
  place = { x, y };
  pointer.style.transform = `translate(${x}px, ${y}px)`;
  tag.style.left = `${Math.min(34, page.clientWidth - x - labelWidth - 10)}px`;
}

function label(words) {
  tag.textContent = words;
  labelWidth = tag.offsetWidth;
  put(place.x, place.y);
}

/** Along a slight curve, quick at first and careful at the end, as a hand does. */
async function travel(mine, x, y) {
  const from = { ...place };
  const length = Math.hypot(x - from.x, y - from.y);
  const bend = { x: (from.x + x) / 2 + (y - from.y) * 0.18, y: (from.y + y) / 2 - (x - from.x) * 0.18 };
  const time = calm.matches ? 0 : 260 + length * 1.1;
  const start = performance.now();
  for (let now = start; now - start < time; ) {
    now = await new Promise(requestAnimationFrame);
    if (mine !== turnNumber) throw new TakenOver();
    const t = 1 - (1 - Math.min(1, Math.max(0, now - start) / time)) ** 3;
    const along = (a, b, c) => (1 - t) ** 2 * a + 2 * (1 - t) * t * b + t ** 2 * c;
    put(along(from.x, bend.x, x), along(from.y, bend.y, y));
  }
  put(x, y);
}

async function bringIntoView(mine, target) {
  const box = target.getBoundingClientRect();
  const frame = shop.getBoundingClientRect();
  if (box.top > frame.top + 8 && box.bottom < frame.bottom - 40) return;
  shop.scrollTo({
    top: shop.scrollTop + box.top - frame.top - frame.height / 3,
    behavior: calm.matches ? "auto" : "smooth",
  });
  let before;
  do {
    before = shop.scrollTop;
    await wait(mine, 120);
  } while (shop.scrollTop !== before);
}

async function use(mine, target, doing) {
  await bringIntoView(mine, target);
  label(doing);
  const box = target.getBoundingClientRect();
  const frame = page.getBoundingClientRect();
  await travel(mine, box.left - frame.left + box.width * 0.55, box.top - frame.top + box.height * 0.5);
  pointer.classList.add("pressing");
  await wait(mine, 130);
  pointer.classList.remove("pressing");
}

async function type(mine, name, label, text) {
  const target = field(name);
  call.textContent = `type name="${label}" text="${text}"`;
  show("ai", "AI is driving", `Typing into "${label}"`);
  target.classList.add("aimed");
  try {
    await use(mine, target, `typing into "${label}"`);
    for (const letter of text) {
      target.value += letter;
      await wait(mine, 45);
    }
  } finally {
    target.classList.remove("aimed");
  }
}

function choose(name) {
  for (const button of shop.querySelectorAll("[data-cabin]")) {
    const isChosen = button.dataset.cabin === name;
    button.setAttribute("aria-pressed", isChosen);
    if (!isChosen) continue;
    part("chosen").textContent = name;
  }
  addUp();
}

function addUp() {
  const chosen = shop.querySelector('[aria-pressed="true"]');
  const nights = field("nights").selectedIndex + 1;
  part("sum").textContent = chosen ? `€${chosen.dataset.price * nights}` : "";
}

const isChosen = () => Boolean(shop.querySelector('[aria-pressed="true"]'));

/** Does the one thing the page needs next, and says whether there was one. */
async function step(mine) {
  if (reserved) return false;
  if (!isChosen()) {
    const words = `Choose ${STAY.cabin}`;
    call.textContent = `click name="${words}"`;
    show("ai", "AI is driving", `Clicking "${words}"`);
    await use(mine, shop.querySelector(`[data-cabin="${STAY.cabin}"]`), `clicking "${words}"`);
    choose(STAY.cabin);
  } else if (!field("who").value) {
    await type(mine, "who", "Your name", STAY.who);
  } else if (!field("day").value) {
    await type(mine, "day", "Arrival", STAY.day);
  } else if (field("nights").selectedIndex === 0) {
    call.textContent = `select name="Nights" options=["${STAY.nights}"]`;
    show("ai", "AI is driving", 'Choosing in "Nights"');
    await use(mine, field("nights"), `choosing ${STAY.nights}`);
    field("nights").value = STAY.nights;
    addUp();
  } else {
    return false;
  }
  return true;
}

async function drive() {
  const mine = ++turnNumber;
  try {
    call.textContent = "look";
    show("ai", "AI is driving", "Looking at the page");
    label("looking");
    pointer.classList.add("here");
    await wait(mine, 900);
    while (await step(mine)) {
      label("");
      await wait(mine, 450);
    }
    if (reserved) finish();
    else askThePerson();
  } catch (problem) {
    if (!(problem instanceof TakenOver)) throw problem;
  }
}

function rest() {
  turnNumber++;
  pointer.classList.remove("here", "pressing");
  label("");
}

function askThePerson() {
  rest();
  call.textContent = `handoff reason="${REASON}"`;
  show("asks", "The AI needs you", REASON);
}

function finish() {
  rest();
  call.textContent = "read";
  show("you", "You are driving", "The AI read the page and is done");
  turn.textContent = "Start again";
}

function takeOver() {
  rest();
  show("you", "You are driving", "The AI waits until you give control back");
}

function startAgain() {
  stay.reset();
  choose(null);
  part("chosen").textContent = "No cabin yet";
  part("thanks").hidden = true;
  shop.scrollTo({ top: 0 });
  reserved = false;
}

turn.addEventListener("click", () => {
  if (demo.dataset.driver === "ai") return takeOver();
  if (turn.textContent === "Start again") startAgain();
  drive();
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && demo.dataset.driver === "ai") takeOver();
});
shop.addEventListener("click", ({ target }) => {
  const button = target.closest("[data-cabin]");
  if (button) choose(button.dataset.cabin);
});
field("nights").addEventListener("change", addUp);
stay.addEventListener("submit", (event) => {
  event.preventDefault();
  const thanks = part("thanks");
  const missing = !isChosen() ? "Choose a cabin first." : !field("day").value ? "Say when you arrive." : "";
  thanks.textContent =
    missing || `${part("chosen").textContent} is yours from ${field("day").value}, for ${field("nights").value}.`;
  reserved = !missing;
  thanks.hidden = false;
  thanks.scrollIntoView({ block: "nearest" });
});

turn.hidden = false;
const frame = page.getBoundingClientRect();
put(frame.width * 0.2, frame.height * 0.75);
show("ai", "AI is driving", "Looking at the page");
if (calm.matches) {
  takeOver();
} else {
  const seen = new IntersectionObserver(
    ([entry]) => {
      if (!entry.isIntersecting) return;
      seen.disconnect();
      if (turnNumber === 0) drive();
    },
    { threshold: 0.35 },
  );
  seen.observe(demo);
}
