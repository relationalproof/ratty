// Compare two independent Wasm modules. Pass only owned bytes between them.
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {loadRatty} from "../../bindings/js/ratty.mjs";

const Terminal = await loadRatty(readFileSync("build/wasm/ratty.wasm"));
const source = readFileSync("build/public/wasm/bin/ghostty-vt.wasm");
const {instance: {exports: vt}} = await WebAssembly.instantiate(source);
const word = p => new DataView(vt.memory.buffer).getUint32(p, true);
const check = status => assert.equal(status, 0);

// A constructor may grow memory. Read each slot through the current buffer.
assert.equal(vt.ghostty_wasm_alloc(0), 0);
vt.ghostty_wasm_free(0, 0);
assert.equal(vt.ghostty_wasm_take_opaque(0), 0);
vt.ghostty_wasm_free_opaque(0);
const slot = vt.ghostty_wasm_alloc_opaque();
assert.ok(slot);
function take(status) {
  assert.ok(word(slot));
  check(status);
  const handle = vt.ghostty_wasm_take_opaque(slot);
  assert.ok(handle);
  assert.equal(vt.ghostty_wasm_take_opaque(slot), 0);
  return handle;
}

assert.equal(word(slot), 0);
const encoder = take(vt.ghostty_key_encoder_new(0, slot));
const event = take(vt.ghostty_key_event_new(0, slot));
vt.ghostty_wasm_free_opaque(slot);
const capacity = 128;
const scratch = vt.ghostty_wasm_alloc(capacity + 4);
assert.ok(scratch);
const output = scratch + 4;
function encoded(status) {
  check(status);
  const n = word(scratch);
  assert.ok(n <= capacity);
  return new Uint8Array(vt.memory.buffer, output, n).slice();
}

const terminal = new Terminal(80, 24);
let keys = 0;
try {
  terminal.feed("\x1b[?1004h");
  for (const focused of [true, false]) {
    const expected = encoded(vt.ghostty_focus_encode(+!focused, output, capacity, scratch));
    assert.deepEqual(terminal.focus(focused), expected);
  }
  for (const flags of [0, 1, 3, 8, 31]) {
    // Option 6 takes a pointer to one byte of Kitty keyboard flags.
    new Uint8Array(vt.memory.buffer)[scratch] = flags;
    check(vt.ghostty_key_encoder_set(encoder, 6, scratch));
    terminal.feed("\x1b[=" + flags + "u");
    assert.equal(terminal.state().keyboardFlags, flags);
    for (let key = 0; key < 176; key++) {
      check(vt.ghostty_key_event_set_key(event, key));
      for (const mods of [0, 1, 2, 4, 5, 8, 16, 32, 63]) {
        check(vt.ghostty_key_event_set_mods(event, mods));
        for (const action of [0, 1, 2]) {
          check(vt.ghostty_key_event_set_action(event, action));
          const expected = encoded(vt.ghostty_key_encoder_encode(encoder, event, output, capacity, scratch));
          assert.deepEqual(terminal.key(key, {action, mods}), expected,
            JSON.stringify({flags, key, mods, action}));
          keys++;
        }
      }
    }
  }
} finally {
  terminal.close();
  vt.ghostty_wasm_free(scratch, capacity + 4);
  vt.ghostty_key_event_free(event);
  vt.ghostty_key_encoder_free(encoder);
}
assert.equal(keys, 23760);
console.log(keys + " WebAssembly key events and two focus reports matched");
