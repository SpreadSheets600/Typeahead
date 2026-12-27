type Step = { type: string; becomes?: string; note?: string };
type Scene = { steps: Step[]; offer?: string; undo?: boolean; done: string };

const scenes: Record<string, Scene> = {
  typos: {
    steps: [
      { type: "i ", becomes: "I " },
      { type: "wsa ", becomes: "was ", note: "Space fixes the word" },
      { type: "thinkin gwe ", becomes: "thinking we ", note: "The space came a letter early" },
      { type: "shuold ", becomes: "should ", note: "Space fixes the word" },
      { type: "of went yesterday" },
    ],
    offer: "I was thinking we should *have* *gone* yesterday",
    done: "Tab put it in",
  },
  grammar: {
    steps: [{ type: "she have two cat and is look for a new house" }],
    offer: "she *has* two *cats* and is *looking* for a new house",
    done: "Three small edits, one Tab",
  },
  hindi: {
    steps: [{ type: "mujhe lagta hai kal " }, { type: "milet ", becomes: "milte ", note: "Fixed as Hindi, not English" }, { type: "hain" }],
    done: "Hindi stays Hindi",
  },
  undo: {
    steps: [{ type: "call " }, { type: "aniket ", becomes: "anime ", note: "A name it doesn't know yet" }],
    undo: true,
    done: "Put back, and not changed again",
  },
};

const demo = document.querySelector<HTMLElement>("#demo")!;
const line = demo.querySelector<HTMLElement>(".line-text")!;
const offer = demo.querySelector<HTMLElement>(".offer")!;
const offerText = offer.querySelector<HTMLElement>("span")!;
const note = demo.querySelector<HTMLElement>(".note")!;
const toggle = demo.querySelector<HTMLButtonElement>(".toggle")!;
const tabs = [...demo.querySelectorAll<HTMLButtonElement>("[data-scene]")];
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;

const keys = new Map<string, HTMLElement>();
for (const key of document.querySelectorAll<HTMLElement>("[data-key]")) keys.set(key.dataset.key!, key);

let run = 0;
let playing = !still;
let visible = true;

class Stopped extends Error {}

async function wait(ms: number, id: number) {
  await new Promise((done) => setTimeout(done, ms));
  while (id === run && !(playing && visible)) await new Promise((done) => setTimeout(done, 120));
  if (id !== run) throw new Stopped();
}

function press(code: string, ms = 110) {
  const key = keys.get(code);
  key?.classList.add("down");
  setTimeout(() => key?.classList.remove("down"), ms);
}

const light = (...codes: string[]) => {
  for (const [code, key] of keys) key.classList.toggle("lit", codes.includes(code));
};

function marked(text: string) {
  return text.split("*").map((part, i) => {
    const span = document.createElement(i % 2 ? "b" : "span");
    span.textContent = part;
    return span;
  });
}

function word(text: string) {
  const span = document.createElement("span");
  span.textContent = text;
  line.append(span);
  return span;
}

function fix(span: HTMLElement, text: string) {
  span.textContent = text.trimEnd();
  span.className = "fixed";
  span.after(" ");
}

function reset() {
  line.replaceChildren();
  offer.classList.remove("shown");
  note.textContent = "";
  light();
}

function finished({ steps, offer: better, undo, done }: Scene) {
  reset();
  if (better) {
    for (const { type, becomes, note } of steps) becomes && note ? fix(word(""), becomes) : word(becomes ?? type);
    offerText.replaceChildren(...marked(better));
    offer.classList.add("shown");
    light("Tab");
  } else {
    for (const { type, becomes } of steps) becomes && !undo ? fix(word(""), becomes) : word(type);
    note.textContent = done;
  }
}

async function play(scene: Scene, id: number) {
  reset();
  await wait(500, id);
  for (const step of scene.steps) {
    const span = word("");
    for (const letter of step.type) {
      span.textContent += letter;
      press(letter === " " ? "Space" : `Key${letter.toUpperCase()}`);
      await wait(letter === " " ? 90 : 62, id);
    }
    if (!step.becomes) continue;
    if (!step.note) {
      span.textContent = step.becomes;
      continue;
    }
    fix(span, step.becomes);
    note.textContent = step.note;
    await wait(scene.undo ? 1500 : 620, id);
    if (scene.undo) {
      light("ControlLeft", "KeyZ");
      await wait(500, id);
      press("ControlLeft", 300);
      press("KeyZ", 300);
      await wait(200, id);
      span.textContent = step.type.trimEnd();
      span.className = "";
      note.textContent = scene.done;
      light();
    }
  }
  if (scene.offer) {
    note.textContent = "You pause";
    await wait(900, id);
    offerText.replaceChildren(...marked(scene.offer));
    offer.classList.add("shown");
    light("Tab");
    await wait(2200, id);
    press("Tab", 260);
    await wait(180, id);
    offer.classList.remove("shown");
    line.replaceChildren(...marked(scene.offer).map((part) => {
      if (part.tagName === "B") part.className = "fixed";
      return part;
    }));
    light();
  }
  note.textContent = scene.done;
  await wait(2800, id);
}

async function start(name: string) {
  const id = ++run;
  const names = Object.keys(scenes);
  try {
    for (let i = names.indexOf(name); ; i = (i + 1) % names.length) {
      for (const tab of tabs) tab.setAttribute("aria-pressed", String(tab.dataset.scene === names[i]));
      if (still) return finished(scenes[names[i]]);
      await play(scenes[names[i]], id);
    }
  } catch (error) {
    if (!(error instanceof Stopped)) throw error;
  }
}

function setPlaying(value: boolean) {
  playing = value;
  toggle.setAttribute("aria-label", value ? "Pause the demo" : "Play the demo");
  toggle.dataset.playing = String(value);
}

for (const tab of tabs)
  tab.addEventListener("click", () => {
    if (!still) setPlaying(true);
    start(tab.dataset.scene!);
  });
toggle.addEventListener("click", () => setPlaying(!playing));
toggle.hidden = still;

new IntersectionObserver(([entry]) => (visible = entry.isIntersecting)).observe(demo);
addEventListener("keydown", (event) => keys.get(event.code)?.classList.add("down"));
addEventListener("keyup", (event) => keys.get(event.code)?.classList.remove("down"));
addEventListener("blur", () => keys.forEach((key) => key.classList.remove("down")));

start("typos");
