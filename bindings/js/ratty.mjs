// Each loaded module owns one linear memory. Keep pointers private to this closure.
const encoder = new TextEncoder();
const decoder = new TextDecoder();

function uint(value, max = 0xffffffff) {
  if (!Number.isInteger(value) || value < 0 || value > max) throw new RangeError("Invalid size");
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
    const size = uint(24 + input.length, 0x7fffffff);
    const out = api.ratty_alloc(size) >>> 0;
    if (!out) throw new RangeError("Allocation failed");
    try {
      new Uint8Array(api.memory.buffer, out + 24, input.length).set(input);
      return call(out, out + 24, input.length);
    } finally {
      api.ratty_dealloc(out, size);
    }
  }

  return class Terminal {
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
    snapshot(limit) { return this.#read(api.ratty_v1_snapshot, api.ratty_v1_reader_version(), uint(limit)); }
    imageLimit(bytes) { check(api.ratty_v1_image_limit(this.#handle, uint(bytes))); }
    dropSurface() { check(api.ratty_v1_drop_surface(this.#handle)); }

    // Copy only the dirty regions. A caller may keep these after closing the handle.
    repaint(width, height) {
      return scratch("", out => {
        check(api.ratty_v1_repaint(this.#handle, uint(width), uint(height), -2147483648, 2147483647, out));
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
