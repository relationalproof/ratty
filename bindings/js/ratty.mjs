// Each loaded module owns one linear memory. Keep pointers private to this closure.
const encoder = new TextEncoder();
const decoder = new TextDecoder();

function uint(value, max = 0xffffffff) {
  if (!Number.isInteger(value) || value < 0 || value > max) throw new RangeError("Invalid size");
  return value;
}

function int(value) {
  if (!Number.isInteger(value) || value < -2147483648 || value > 2147483647) throw new RangeError("Invalid coordinate");
  return value;
}

function check(status) {
  if (status) throw new Error("Ratty status " + status);
}

export async function loadRatty(bytes) {
  const {instance: {exports: api}} = await WebAssembly.instantiate(bytes, {});
  if (api.ratty_abi_version() !== 1) throw new Error("Unsupported Ratty ABI");
  const words = (p, n) => new Uint32Array(api.memory.buffer, p, n);
  const copy = (p, n) => new Uint8Array(api.memory.buffer, p, n).slice();
  const restore = Symbol();

  // An export can grow memory. Reacquire all views after each call.
  function scratch(input, call) {
    if (typeof input === "string") input = encoder.encode(input);
    if (!(input instanceof Uint8Array)) throw new TypeError("Expected bytes or a string");
    const size = uint(40 + input.length, 0x7fffffff);
    const out = api.ratty_alloc(size) >>> 0;
    if (!out) throw new RangeError("Allocation failed");
    try {
      new Uint8Array(api.memory.buffer, out + 40, input.length).set(input);
      return call(out, out + 40, input.length);
    } finally {
      api.ratty_dealloc(out, size);
    }
  }

  return class Terminal {
    static get abiVersion() { return api.ratty_abi_version(); }
    static get readerVersion() { return api.ratty_v1_reader_version(); }
    #ptr;
    constructor(cols, rows, history = 0) {
      this.#ptr = scratch(cols === restore ? rows : "", (out, data, len) => {
        check(cols === restore ? api.ratty_v1_restore(data, len, out) :
          api.ratty_v1_new(uint(cols, 65535), uint(rows, 65535), uint(history), out));
        return words(out, 1)[0];
      });
    }
    static restore(bytes) { return new Terminal(restore, bytes); }
    get #handle() {
      if (!this.#ptr) throw new Error("Terminal closed");
      return this.#ptr;
    }
    close() {
      if (this.#ptr) api.ratty_v1_free(this.#ptr);
      this.#ptr = 0;
    }
    feed(input) {
      return scratch(input, (out, data, len) => {
        check(api.ratty_v1_feed(this.#handle, data, len, out));
        return words(out, 1)[0];
      });
    }
    resize(cols, rows, w = 8, h = 16) {
      check(api.ratty_v1_resize(this.#handle, uint(cols, 65535), uint(rows, 65535), uint(w), uint(h)));
    }
    #read(fn, ...args) {
      return scratch("", out => {
        check(fn(this.#handle, ...args, out));
        return copy(...words(out, 2));
      });
    }
    text() { return decoder.decode(this.#read(api.ratty_v1_text)); }
    events() { return this.#read(api.ratty_v1_events); }
    snapshot(limit, reader = Terminal.readerVersion) {
      return this.#read(api.ratty_v1_snapshot, uint(reader, 65535), uint(limit));
    }
    state() {
      return scratch("", out => {
        check(api.ratty_v1_state(this.#handle, out));
        const [cols, rows, x, y, snapshotVersion] = new Uint16Array(api.memory.buffer, out, 5);
        const [visible, pendingWrap, alternate, keyboardFlags] = copy(out + 10, 4);
        const [history, images, placements, frames, decodedBytes, pendingBytes] = words(out + 16, 6);
        return {cols, rows, x, y, snapshotVersion, visible: !!visible, pendingWrap: !!pendingWrap,
          alternate: !!alternate, keyboardFlags, history, images, placements, frames, decodedBytes, pendingBytes};
      });
    }
    cell(x, y) {
      return scratch("", out => {
        check(api.ratty_v1_cell(this.#handle, uint(x, 65535), int(y), out));
        const [base, n, fg, bg, underlineColor] = words(out, 5);
        const flags = new Uint16Array(api.memory.buffer, out + 20, 1)[0];
        const [kind, underline, wrapped] = copy(out + 22, 3);
        return {text: decoder.decode(copy(base, n)), fg, bg, underlineColor, flags, kind, underline, wrapped: !!wrapped};
      });
    }
    dirtyRows() {
      const b = this.#read(api.ratty_v1_dirty_rows);
      return Array.from(new Uint16Array(b.buffer));
    }
    focus(focused) { return this.#read(api.ratty_v1_focus, Number(!!focused)); }
    pasteCheck(input) {
      return scratch(input, (out, p, n) => {
        check(api.ratty_v1_paste_check(this.#handle, p, n, out));
        return !!copy(out, 1)[0];
      });
    }
    paste(input) {
      return scratch(input, (out, p, n) => {
        check(api.ratty_v1_paste(this.#handle, p, n, out));
        return copy(...words(out, 2));
      });
    }
    key(key, {action = 1, mods = 0, consumed = 0, composing = false, unshifted = 0, text = ""} = {}) {
      return scratch(text, (out, p, n) => {
        check(api.ratty_v1_key(this.#handle, uint(key, 175), uint(action, 2), uint(mods, 63),
          uint(consumed, 63), Number(!!composing), uint(unshifted), p, n, out));
        return copy(...words(out, 2));
      });
    }
    mouse(action, button, mods, held, x, y) {
      return this.#read(api.ratty_v1_mouse, uint(action, 2), uint(button, 11),
        uint(mods, 63), Number(!!held), int(x), int(y));
    }
    tick(ms) {
      return scratch("", out => {
        check(api.ratty_v1_tick(this.#handle, uint(ms), out));
        return !!copy(out, 1)[0];
      });
    }
    paint(width, height) { return this.#read(api.ratty_v1_paint, uint(width), uint(height)); }
    imageLimit(bytes) { check(api.ratty_v1_image_limit(this.#handle, uint(bytes))); }
    dropSurface() { check(api.ratty_v1_drop_surface(this.#handle)); }

    // Copy only the dirty regions. A caller may keep these after closing the handle.
    repaint(width, height, minZ = -2147483648, maxZ = 2147483647) {
      return scratch("", out => {
        check(api.ratty_v1_repaint(this.#handle, uint(width), uint(height), int(minZ), int(maxZ), out));
        const [base, , rects, count, stride] = words(out, 5);
        return Array.from({length: count}, (_, i) => {
          const [x, y, w, h] = words(rects + 16 * i, 4);
          const pixels = new Uint8Array(w * h * 4);
          for (let row = 0; row < h; ++row) {
            const src = base + (y + row) * stride + 4 * x;
            pixels.set(new Uint8Array(api.memory.buffer, src, 4 * w), row * 4 * w);
          }
          return {x, y, width: w, height: h, pixels};
        });
      });
    }
  };
}
