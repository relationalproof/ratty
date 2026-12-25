import {readFileSync} from "node:fs";
import {loadRatty} from "../bindings/js/ratty.mjs";

const Terminal = await loadRatty(readFileSync("build/wasm/ratty.wasm"));
const terminal = Terminal.restore(readFileSync(0));
if (terminal.state().snapshotVersion === 6) {
  terminal.feed("b\x1b[1;1H");
} else {
  terminal.feed(Uint8Array.of(0x95, 0x8c));
}
if (terminal.state().snapshotVersion === 5) {
  terminal.feed("\x1b_Ga=p,i=7,C=1\x1b\\");
}
terminal.feed("\x1b[");
if (terminal.state().snapshotVersion === 4 && !terminal.tick(10)) {
  throw new Error("Expected the second frame");
}
process.stdout.write(terminal.snapshot(65536));
terminal.close();
