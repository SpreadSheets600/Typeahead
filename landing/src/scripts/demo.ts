type Step =
  | { text: string }
  | { slip: string; fix: string; why: string; atEnd?: boolean }
  | { typed: string; offers: string[]; why: string }
  | { end: string };

const scenes: Record<string, Step[]> = {
  chat: [
    { text: "I " },
    { slip: "could of", fix: "could have", why: "Fixed when the sentence ended", atEnd: true },
    { text: " sworn I left " },
    { slip: "teh", fix: "the", why: "Fixed when you finished the word" },
    { text: " keys on my desk" },
    { end: "." },
  ],
  email: [
    { text: "The last page " },
    { slip: "ofthe", fix: "of the", why: "Two words split apart" },
    { text: " report is " },
    { slip: "brom", fix: "from", why: "The sentence made it clear", atEnd: true },
    { text: " Maya. See you " },
    { typed: "tom", offers: ["tomorrow", "Tom", "tomato"], why: "Finished with Tab" },
  ],
  notes: [
    { text: "Send the parcel to " },
    { slip: ";office", fix: "14 Lake Road, 2nd floor", why: "Your saved shortcut" },
    { text: " and ask for " },
    { slip: "a apple", fix: "an apple", why: "Fixed when the sentence ended", atEnd: true },
    { text: " crate" },
    { end: "." },
  ],
};

const earlier: Record<string, string> = {
  chat: "Are you on your way?",
  email: "Hi Sam,",
  notes: "Moving day",
};

const sheet = document.querySelector<HTMLElement>("#sheet")!;
const log = document.querySelector<HTMLElement>("#log")!;
const tabs = document.querySelectorAll<HTMLButtonElement>("[data-scene]");
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
let run = 0;

async function play(name: string) {
  const id = ++run;
  const wait = (ms: number) => new Promise<void>((done) => setTimeout(done, still ? 0 : ms));
  const caret = document.createElement("i");
  caret.className = "caret";
  const above = document.createElement("span");
  above.className = "earlier";
  above.textContent = earlier[name];
  sheet.replaceChildren(above, caret);
  log.replaceChildren();

  const add = () => {
    const span = document.createElement("span");
    caret.before(span);
    return span;
  };
  const type = async (span: HTMLElement, text: string) => {
    for (const letter of text) {
      if (id !== run) return;
      span.textContent += letter;
      await wait(letter === " " ? 70 : 48);
    }
  };
  const note = (from: string, to: string, why: string) => {
    const item = document.createElement("li");
    const change = document.createElement("b");
    const before = document.createElement("s");
    before.textContent = from;
    change.append(before, to);
    const reason = document.createElement("span");
    reason.textContent = why;
    item.append(change, reason);
    log.append(item);
  };

  const waiting: (() => void)[] = [];
  for (const step of scenes[name]) {
    if (id !== run) return;
    const span = add();
    if ("text" in step) {
      await type(span, step.text);
    } else if ("end" in step) {
      await type(span, step.end);
      await wait(420);
      if (id !== run) return;
      waiting.splice(0).forEach((fix) => fix());
    } else if ("offers" in step) {
      await type(span, step.typed);
      const strip = document.createElement("div");
      strip.className = "strip";
      strip.append(
        ...step.offers.map((offer) => Object.assign(document.createElement("span"), { textContent: offer })),
      );
      sheet.append(strip);
      const room = sheet.clientWidth - strip.offsetWidth - 16;
      strip.style.left = `${Math.max(16, Math.min(caret.offsetLeft - 40, room))}px`;
      strip.style.top = `${caret.offsetTop + caret.offsetHeight + 12}px`;
      await wait(1500);
      strip.remove();
      if (id !== run) return;
      span.textContent = step.offers[0];
      span.className = "fixed";
      note(step.typed, step.offers[0], step.why);
      waiting.splice(0).forEach((fix) => fix());
    } else {
      await type(span, step.slip);
      span.className = "slip";
      const fix = () => {
        span.textContent = step.fix;
        span.className = "fixed";
        note(step.slip, step.fix, step.why);
      };
      if (step.atEnd) waiting.push(fix);
      else {
        await wait(320);
        if (id !== run) return;
        fix();
        await wait(260);
      }
    }
  }
}

for (const tab of tabs) {
  tab.addEventListener("click", () => {
    tabs.forEach((other) => other.setAttribute("aria-pressed", String(other === tab)));
    play(tab.dataset.scene!);
  });
}
play("chat");

// Which reading wins
const examples = {
  brom: {
    before: "The parcel is ",
    after: " Maya.",
    reads: [["from", "The parcel is from Maya", 94], ["broom", "The parcel is broom Maya", 16], ["bros", "The parcel is bros Maya", 9]],
  },
  "a dmake": {
    before: "We talk it over ",
    after: " a plan.",
    reads: [["and make", "We talk it over and make a plan", 91], ["a make", "We talk it over a make a plan", 14], ["a drake", "We talk it over a drake a plan", 7]],
  },
  "three are": {
    before: "",
    after: " two seats left.",
    reads: [["there are", "There are two seats left", 95], ["three are", "Three are two seats left", 18], ["these are", "These are two seats left", 41]],
  },
} as const;
const typed = document.querySelector<HTMLElement>("#typed")!;
const reads = document.querySelectorAll<HTMLElement>("#reads li");
const picks = document.querySelectorAll<HTMLButtonElement>("[data-read]");
for (const pick of picks) {
  pick.addEventListener("click", () => {
    picks.forEach((other) => other.setAttribute("aria-pressed", String(other === pick)));
    const slip = pick.dataset.read as keyof typeof examples;
    const { before, after, reads: options } = examples[slip];
    const mark = document.createElement("mark");
    mark.textContent = before ? slip : slip[0].toUpperCase() + slip.slice(1);
    typed.replaceChildren(before, mark, after);
    options.forEach(([word, sentence, fit], i) => {
      reads[i].querySelector("span")!.textContent = word;
      reads[i].querySelector("p")!.textContent = sentence;
      reads[i].style.setProperty("--fit", `${fit}%`);
    });
  });
}

// What each check looks at
const scope = document.querySelector<HTMLElement>("#scope")!;
const scopeNote = document.querySelector<HTMLElement>("#scope-note")!;
const moments = document.querySelectorAll<HTMLButtonElement>("[data-on]");
for (const moment of moments) {
  moment.addEventListener("click", () => {
    moments.forEach((other) => other.setAttribute("aria-pressed", String(other === moment)));
    const on = moment.dataset.on!.split(",");
    scope.querySelectorAll("span").forEach((word, i) => word.classList.toggle("on", on.includes(String(i))));
    scopeNote.textContent = moment.dataset.note!;
  });
}

const care = document.querySelector<HTMLElement>("#care")!;
const levels = document.querySelectorAll<HTMLButtonElement>("[data-care]");
for (const level of levels) {
  level.addEventListener("click", () => {
    levels.forEach((other) => other.setAttribute("aria-pressed", String(other === level)));
    care.textContent = level.dataset.care!;
  });
}
