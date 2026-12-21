// A small stand-in for the real engine: a handful of fixed rules, enough to show the feel.
const WORDS: Record<string, string> = {
  teh: "the", dont: "don't", cant: "can't", wont: "won't", recieve: "receive", definately: "definitely",
  seperate: "separate", adress: "address", becuase: "because", thier: "their", wich: "which",
  tommorow: "tomorrow", freind: "friend", alot: "a lot",
};
const PHRASES: [RegExp, string | ((m: string) => string)][] = [
  [/\byour welcome\b/i, "you're welcome"],
  [/\bcould of\b/i, "could have"],
  [/\bits not\b/i, "it's not"],
  [/\ba (apple|orange|egg|hour|idea)\b/i, (m) => "an " + m.split(" ")[1]],
  [/\b(\w+) \1\b/i, (m) => m.split(" ")[0]],
];

export interface Fix { out: string; before: string; from: string; to: string }

export function fix(v: string): Fix | null {
  const m = v.match(/(\S+)(\s)$/);
  if (!m) return null;
  const word = m[1];
  const head = v.slice(0, -m[0].length);
  let from: string | null = null;
  let to = "";
  let out = v;

  const rep = WORDS[word.toLowerCase()];
  if (rep) {
    from = word;
    to = word[0] !== word[0].toLowerCase() ? rep[0].toUpperCase() + rep.slice(1) : rep;
    out = head + to + m[2];
  } else if (word === "i") {
    from = word; to = "I"; out = head + "I" + m[2];
  } else {
    for (const [re, r] of PHRASES) {
      const t = v.trimEnd().match(new RegExp(re.source + "$", re.flags));
      if (!t) continue;
      from = t[0];
      to = typeof r === "function" ? r(t[0]) : r;
      out = v.trimEnd().slice(0, -from.length) + to + m[2];
      break;
    }
  }
  if (!from) return null;

  const before = out.slice(0, out.length - to.length - m[2].length);
  if (/(^|[.!?]\s+)$/.test(before) && to[0] !== to[0].toUpperCase()) {
    out = before + to[0].toUpperCase() + to.slice(1) + m[2];
  }
  return { out, before: v, from, to };
}
