import { useRef, useState } from "react";
import { fix, type Fix } from "./useFixer";
import SpotlightCard from "./components/rb/SpotlightCard";

export default function TryBox() {
  const [value, setValue] = useState("");
  const [log, setLog] = useState<{ from: string; to: string }[]>([]);
  const last = useRef<Fix | null>(null);

  function onChange(e: React.ChangeEvent<HTMLTextAreaElement>) {
    const next = e.target.value;
    const native = e.nativeEvent as InputEvent;
    if (native.inputType === "deleteContentBackward" && last.current && next === last.current.out.slice(0, -1)) {
      setValue(last.current.before.slice(0, -1));
      last.current = null;
      return;
    }
    if (native.inputType === "insertText" && native.data === " " || native.inputType === "insertLineBreak") {
      const r = fix(next);
      if (r) {
        setValue(r.out);
        setLog((l) => [{ from: r.from, to: r.to }, ...l].slice(0, 6));
        last.current = r;
        return;
      }
    }
    last.current = null;
    setValue(next);
  }

  return (
    <div className="grid gap-5 md:grid-cols-[1.25fr_1fr]">
      <div>
        <textarea
          value={value}
          onChange={onChange}
          spellCheck={false}
          aria-label="Try typing here"
          placeholder="Try: teh dog dont like its bath, i think your welcome to come"
          className="min-h-52 w-full resize-y rounded-2xl border border-line bg-panel p-5 text-lg text-ink placeholder:text-dim/70"
        />
        <p className="mt-3 text-sm text-dim">Press <kbd>Backspace</kbd> right after a fix to take it back, as in the app.</p>
      </div>
      <SpotlightCard className="rounded-2xl border border-line bg-panel p-5" spotlightColor="rgba(240,180,41,0.18)">
        <h3 className="mb-3 text-sm font-medium text-dim">Fixes so far</h3>
        <ul aria-live="polite" className="grid gap-2 font-mono text-[15px]">
          {log.length === 0 && <li className="text-dim">Nothing yet. Finish a word with a space.</li>}
          {log.map((l, i) => (
            <li key={i + l.from}><span className="text-dim line-through decoration-amber/60">{l.from}</span> <span className="text-dim">→</span> <span className="text-ok">{l.to}</span></li>
          ))}
        </ul>
      </SpotlightCard>
    </div>
  );
}
