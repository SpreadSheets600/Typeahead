import screenImage from "./screen.webp";
import recording from "../../.github/assests/demo.mp4";
import { createRoot } from "react-dom/client";
import { useState } from "react";
import { TextCursor as Logo, ArrowUpRight } from "lucide-react";
import "@fontsource-variable/geist";
import "./site.css";
const repo = "https://github.com/SpreadSheets600/Typeahead";
const download = "https://github.com/SpreadSheets600/Typeahead/releases/latest";
function Action() {
  return (
    <a className="action" href={download}>
      Download for Windows
      <ArrowUpRight size={18} />
    </a>
  );
}
function Site() {
  const [fixed, set] = useState(false);
  return (
    <>
      <header>
        <strong>
          <Logo aria-hidden="true" size={29} />
          Typeahead
        </strong>
        <a href={repo}>
          GitHub <ArrowUpRight size={16} />
        </a>
      </header>
      <main>
        <section className="desk">
          <h1>
            Write at the speed
            <br />
            of{" "}
            <span>
              thought.
              <svg viewBox="0 0 400 30" aria-hidden="true">
                <path
                  d="M4 22 Q160 -6 397 16 Q210 9 80 28"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="6"
                />
              </svg>
            </span>
          </h1>
          <p>
            Typeahead fixes spelling and grammar as you type in Windows apps.
            Every correction happens on your PC.
          </p>
          <Action />
          <article>
            <div>
              Message draft <small>Interactive example</small>
            </div>
            <p aria-live="polite">
              I {fixed ? <ins>could have</ins> : <del>could of</del>} sworn I
              left {fixed ? <ins>the</ins> : <del>teh</del>} keys on my desk.
              <b />
            </p>
            <button onClick={() => set(!fixed)}>
              {fixed ? "Undo corrections" : "Fix this sentence"}
            </button>
          </article>
        </section>
        <section className="capture">
          <h2>Watch Typeahead in use</h2>
          <figure>
            <div>
              <video
                controls
                playsInline
                preload="none"
                poster={screenImage}
                src={recording}
                aria-label="Typeahead running in a Windows text editor"
              />
            </div>
            <figcaption>
              A recording from the Windows app.{" "}
              <a href={screenImage} target="_blank" rel="noopener">
                Open screenshot ↗
              </a>
            </figcaption>
          </figure>
        </section>
        <section className="split">
          <h2>One word at a time.</h2>
          <div className="copy">
            <p>
              Finish a word and Typeahead checks it. If you’ve already moved on,
              it skips the change. Press Backspace to undo a fix.
            </p>
            <p>Writing code in a terminal? Typeahead leaves it alone.</p>
          </div>
        </section>
        <section className="split">
          <h2>Prefer suggestions?</h2>
          <div className="copy">
            <p>
              Turn on the suggestion strip and press Tab to accept the first
              word. You can keep typing to ignore it.
            </p>
            <a href={repo + "#how-it-works"}>Read how corrections work ↗</a>
          </div>
        </section>
      </main>
      <footer>
        <a href={repo}>Typeahead on GitHub</a>
        <Action />
      </footer>
    </>
  );
}
createRoot(document.getElementById("root")!).render(<Site />);
