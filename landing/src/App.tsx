import Dither from "./components/rb/Dither";
import SplitText from "./components/rb/SplitText";
import ShinyText from "./components/rb/ShinyText";
import StarBorder from "./components/rb/StarBorder";
import Magnet from "./components/rb/Magnet";
import SpotlightCard from "./components/rb/SpotlightCard";
import CountUp from "./components/rb/CountUp";
import ScrollReveal from "./components/rb/ScrollReveal";
import GlareHover from "./components/rb/GlareHover";
import TextType from "./components/rb/TextType";
import FadeContent from "./components/rb/FadeContent";
import TryBox from "./TryBox";

const RELEASE = "https://github.com/SpreadSheets600/Typeahead/releases/latest";
const REPO = "https://github.com/SpreadSheets600/Typeahead";
const reduce = typeof window !== "undefined" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

const features = [
  { t: "Spelling", d: "Swapped letters, a neighbouring key, a dropped or doubled letter, and words run together. Contractions and valid word forms are never touched." },
  { t: "Grammar and capitals", d: "New sentences get a capital and \"I\" always does. It catches \"a apple\", \"your welcome\", \"its not\", \"could of\", \"the the\" and \"their going\"." },
  { t: "English first, Hinglish and Banglish too", d: "Hindi and Bengali written in English letters are known words and are never \"corrected\". One switch turns this off." },
  { t: "Emoji and shortcuts", d: "Type ;email and a space to insert your address. With suggestions on, ;crying face searches every emoji by name." },
];

const stats = [
  { to: 0, suffix: "", label: "correct words changed, out of 864 in the checker test" },
  { to: 89, suffix: "%", label: "of 89 injected typos repaired" },
  { to: 24, suffix: " ms", label: "for one suggestion, off the typing thread" },
  { to: 4.1, suffix: " MB", label: "character model, 4M parameters, int8", decimals: 1 },
];

export default function App() {
  return (
    <>
      <header className="relative isolate overflow-hidden">
        <div className="absolute inset-0 -z-10 opacity-45" aria-hidden="true">
          <Dither waveColor="#f0b429" backgroundColor="#0f1115" colorNum={4} pixelSize={3} waveAmplitude={0.25} waveSpeed={0.03} disableAnimation={reduce} enableMouseInteraction />
        </div>
        <div className="absolute inset-0 -z-10 bg-gradient-to-b from-bg/20 via-bg/60 to-bg" aria-hidden="true" />

        <nav className="mx-auto flex max-w-6xl items-center justify-between px-6 py-5 text-[15px]">
          <a href="#" className="flex items-center gap-2.5 font-semibold"><img src="./icon.png" alt="" className="size-7" />Typeahead</a>
          <div className="flex gap-6 text-dim">
            <a href="#try" className="hover:text-ink">Try it</a>
            <a href="#how" className="hover:text-ink">How it works</a>
            <a href={REPO} className="hover:text-ink">GitHub</a>
          </div>
        </nav>

        <div className="mx-auto max-w-6xl px-6 pb-20 pt-16 md:pt-28">
          <SplitText tag="h1" text="Fix the typo as you type it." splitType="words" delay={60} duration={0.9} from={{ opacity: 0, y: 40 }} to={{ opacity: 1, y: 0 }}
            className="max-w-4xl text-5xl font-semibold leading-[1.02] tracking-tight md:text-8xl" textAlign="left" trigger="load" />
          <p className="mt-7 max-w-xl text-xl text-dim">
            <ShinyText text="Typeahead sits in your Windows tray and corrects spelling, capitals and common grammar slips in any app, the moment you finish a word." color="#9a9ea8" shineColor="#f6e2b0" speed={4} />
          </p>
          <div className="mt-9 flex flex-wrap items-center gap-4">
            <Magnet magnetStrength={0.35} padding={60}>
              <StarBorder as="a" href={RELEASE} color="#f0b429" backgroundColor="#f0b429" textColor="#1a1405" className="font-semibold">Download for Windows</StarBorder>
            </Magnet>
            <a href="#try" className="rounded-full border border-line px-6 py-3.5 font-medium text-ink hover:border-dim">See it work</a>
          </div>

          <div className="mt-16 font-mono text-2xl text-dim md:text-3xl" aria-hidden="true">
            <TextType text={["teh quick brwon fox", "i dont know wich one", "your welcome to join"]} typingSpeed={55} pauseDuration={1400} deletingSpeed={25} cursorCharacter="▍" />
          </div>
        </div>
      </header>

      <main className="mx-auto max-w-6xl px-6">
        <FadeContent blur duration={900}>
          <GlareHover width="100%" height="auto" background="#171a20" borderColor="#2a2e37" borderRadius="20px" glareColor="#f0b429" glareOpacity={0.18} className="mt-4 overflow-hidden">
            <video src="./demo.mp4" poster="./demo.gif" autoPlay loop muted playsInline aria-label="Typeahead fixing typos while typing" className="block max-h-[380px] w-full object-cover object-top" />
          </GlareHover>
        </FadeContent>

        <section id="try" className="pt-28">
          <h2 className="mb-3 max-w-2xl text-4xl font-semibold tracking-tight md:text-5xl">Type something wrong.</h2>
          <p className="mb-9 max-w-xl text-dim">This box imitates a few of the fixes so you can feel the rhythm. It is a small sample written for this page, not the real engine.</p>
          <TryBox />
        </section>

        <section className="pt-28">
          <h2 className="mb-3 max-w-2xl text-4xl font-semibold tracking-tight md:text-5xl">Quiet, quick and careful.</h2>
          <p className="mb-9 max-w-xl text-dim">It only changes a word when it is sure. Otherwise it leaves your words alone.</p>
          <div className="grid gap-4 md:grid-cols-2">
            {features.map((f) => (
              <SpotlightCard key={f.t} className="rounded-2xl border border-line bg-panel p-7" spotlightColor="rgba(240,180,41,0.16)">
                <h3 className="mb-2 text-xl font-semibold">{f.t}</h3>
                <p className="text-dim">{f.d}</p>
              </SpotlightCard>
            ))}
          </div>
        </section>

        <section id="how" className="pt-28">
          <h2 className="mb-9 max-w-2xl text-4xl font-semibold tracking-tight md:text-5xl">Stays out of your way.</h2>
          <ScrollReveal baseOpacity={0.15} blurStrength={4} textClassName="!text-3xl md:!text-4xl !leading-snug !font-medium">
            Terminals are left alone, and so are command words like cd and git. If you keep typing while a fix is being prepared, the fix is dropped instead of garbling your words. Passwords are never read.
          </ScrollReveal>
          <dl className="mt-10 grid max-w-2xl gap-x-8 gap-y-3 md:grid-cols-[auto_1fr]">
            <dt><kbd>Backspace</kbd></dt><dd className="text-dim">Undo a fix. Twice, and the word is yours.</dd>
            <dt><kbd>Tab</kbd></dt><dd className="text-dim">Take the first suggestion, when the strip is on.</dd>
            <dt><kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>Space</kbd></dt><dd className="text-dim">Show or hide the suggestion strip.</dd>
          </dl>
        </section>

        <section className="pt-28">
          <h2 className="mb-9 max-w-2xl text-4xl font-semibold tracking-tight md:text-5xl">Measured, not guessed.</h2>
          <div className="grid grid-cols-2 gap-x-6 gap-y-10 border-t border-line pt-10 md:grid-cols-4">
            {stats.map((s) => (
              <div key={s.label}>
                <div className="text-5xl font-semibold tracking-tight text-amber md:text-6xl">
                  <CountUp to={s.to} suffix={s.suffix} decimals={s.decimals ?? 0} duration={1.6} />
                </div>
                <p className="mt-2 text-sm text-dim">{s.label}</p>
              </div>
            ))}
          </div>
          <p className="mt-10 max-w-3xl text-dim">
            Typeahead ranks candidates one edit away from your word by how likely the slip is and how well the word fits the sentence. It scores a dozen candidates instead of generating text, so it is fast enough to run on every word. It is a single Rust exe and the language data is inside it. Your words, settings and dictionary stay in a folder on your computer, and a new word is only learned after repeated use.
          </p>
        </section>

        <section className="py-28">
          <div className="relative overflow-hidden rounded-3xl border border-line bg-panel px-8 py-20 text-center">
            <h2 className="mx-auto mb-4 max-w-xl text-4xl font-semibold tracking-tight md:text-5xl">Get Typeahead.</h2>
            <p className="mx-auto mb-8 max-w-lg text-dim">Download typeahead.exe and run it. It starts in the tray, and a right-click opens Pause, Settings and the editor. Windows may ask you to confirm the first run because the exe is not code-signed.</p>
            <Magnet magnetStrength={0.3} padding={60} wrapperClassName="inline-block">
              <StarBorder as="a" href={RELEASE} color="#f0b429" backgroundColor="#f0b429" textColor="#1a1405" className="font-semibold">Latest release on GitHub</StarBorder>
            </Magnet>
          </div>
        </section>
      </main>

      <footer className="mx-auto flex max-w-6xl flex-wrap justify-between gap-3 px-6 pb-12 text-sm text-dim">
        <span>Typeahead by SpreadSheets600</span>
        <a href={REPO} className="underline">Source on GitHub</a>
      </footer>
    </>
  );
}
