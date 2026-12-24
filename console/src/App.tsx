import { words } from "./App.words.ts";
import { Frame } from "./frame/Frame.tsx";
import "./frame/Beside.css";
import "./frame/States.css";

/** Until the console's screens are built, the frame and a sentence that says so. */
export const App = () => (
  <Frame organization={words.name} me="">
    <div className="leaves alone">
      <div className="leaf dead-end">
        <h1>{words.title}</h1>
        <p>{words.detail}</p>
      </div>
    </div>
  </Frame>
);
