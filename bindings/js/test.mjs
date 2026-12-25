import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {deflateSync} from "node:zlib";
import {loadRatty} from "./ratty.mjs";

const bytes = readFileSync(process.argv[2] ?? "build/wasm/ratty.wasm");
assert.deepEqual(WebAssembly.Module.imports(new WebAssembly.Module(bytes)), []);
const Terminal = await loadRatty(bytes);
assert.throws(() => new Terminal(65537, 2), RangeError);
assert.throws(() => new Terminal(0, 1), /status 1/);
assert.throws(() => Terminal.restore(new Uint8Array()), /status/);
assert.equal(Terminal.readerVersion, 6);
for (const v of [1, 2, 3, 4, 5, 6]) {
  const data = readFileSync("tests/fixtures/terminal-v" + v + ".bin");
  const t = Terminal.restore(data);
  assert.deepEqual(t.snapshot(data.length), new Uint8Array(data));
  assert.throws(() => t.snapshot(data.length - 1), /status 3/);
  if (v === 6) {
    assert.throws(() => t.snapshot(data.length, 5), /status 2/);
    assert.equal(t.feed("b"), 1);
    assert.equal(t.text(), "ab\nbb");
    assert.equal(t.snapshot(65536, 1)[8], 1);
  } else {
    assert.equal(t.feed(Uint8Array.of(0x95, 0x8c)), 2);
    assert.equal(t.text(), v === 3 ? "\n ab界" : "ab界\n");
  }
  if (v === 4) {
    assert.equal(t.tick(10), true);
    assert.equal(t.tick(10), false);
  }
  t.close();
  t.close();
  assert.throws(() => t.text(), /closed/);
}
const early = new Terminal(8, 3);
early.imageLimit(4096);
early.feed("\x1b_Ga=T,i=7,s=1,v=1;/wAA/w==\x1b\\");
assert.deepEqual(early.paint(1, 1), new Uint8Array(4));
const resumed = Terminal.restore(early.snapshot(65536));
early.close();
assert.deepEqual(resumed.repaint(1, 1)[0].pixels, new Uint8Array(4));
resumed.resize(8, 3, 8, 16);
assert.deepEqual(resumed.repaint(1, 1)[0].pixels, Uint8Array.of(255, 0, 0, 255));
assert.deepEqual(resumed.repaint(1, 1), []);
resumed.feed("X");
assert.equal(resumed.text(), "X\n\n");
resumed.close();

const t = new Terminal(10, 4);
assert.equal(t.feed("\x07".repeat(300)), 256);
assert.equal(t.events().length, 256);
assert.equal(t.feed("\x07".repeat(44)), 44);
assert.equal(t.events().length, 44);
t.resize(10, 4);
t.imageLimit(4096);
const [full] = t.repaint(80, 64);
assert.equal(full.pixels.length, 80 * 64 * 4);
assert.deepEqual(t.repaint(80, 64), []);
const red = deflateSync(Uint8Array.of(255, 0, 0)).toString("base64");
t.feed("\x1b[2;3H\x1b_Ga=T,i=7,f=24,s=1,v=1,c=1,r=1,C=1,o=z;" + red + "\x1b\\");
const [tile] = t.repaint(80, 64);
assert.deepEqual([tile.x, tile.y, tile.width, tile.height], [16, 16, 8, 16]);
assert.deepEqual(tile.pixels.slice(0, 4), Uint8Array.of(255, 0, 0, 255));
t.feed("\x1b_Ga=d,d=A;\x1b\\");
assert.ok(t.repaint(80, 64)[0].pixels.every(b => !b));
t.dropSurface();
assert.equal(t.repaint(80, 64)[0].width, 80);
t.close();
assert.equal(tile.pixels[0], 255);
console.log("WebAssembly migration, backpressure, and compressed RGBA updates passed");

assert.equal(Terminal.abiVersion, 1);
const s = new Terminal(8, 2, 2);
assert.deepEqual(s.dirtyRows(), [0, 1]);
assert.deepEqual(s.dirtyRows(), []);
s.feed("A\r\n\x1b[31m界\r\nB");
assert.equal(s.state().history, 1);
assert.equal(s.cell(0, -1).text, "A");
assert.deepEqual(s.cell(0, 0), {text: "界", fg: 1, bg: 256, underlineColor: 256,
  flags: 0, kind: 2, underline: 0, wrapped: false});
assert.equal(s.cell(1, 0).kind, 3);
assert.throws(() => s.cell(0, -4294967296), RangeError);
assert.throws(() => s.cell(8, 0), /status 1/);
s.resize(10, 4);
s.feed("\x1b[?1;1004;1000;1006;2004h");
const decode = b => new TextDecoder().decode(b);
assert.equal(decode(s.focus(true)), "\x1b[I");
assert.ok(s.pasteCheck("\x1b[201~"));
assert.equal(decode(s.paste("a\nb")), "\x1b[200~a\nb\x1b[201~");
assert.equal(decode(s.key(78)), "\x1bOA");
assert.equal(decode(s.mouse(0, 1, 0, true, 8, 16)), "\x1b[<0;2;2M");
assert.equal(s.tick(100), false);
assert.equal(s.paint(80, 64).length, 20480);
assert.throws(() => s.repaint(80, 64, 7, 3), /status 1/);
s.close();
