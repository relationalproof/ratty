# Rendering terminal images

Ratty starts with graphics disabled. Choose one mode per terminal. Switching modes clears the built-in image store. Both opt-ins survive a terminal reset, which drops all stored images and incomplete transfers.

- Call `set_image_limit(bytes_per_screen)` with a nonzero decoded pixel budget for the built-in engine. Drain `Event::PtyWrite` for Kitty replies. Pass zero to disable it.
- Call `set_graphics_host(true)` for [raw packets](HOST.md#kitty-clipboard-and-graphics) if the host supplies its own engine.

## Paint a red cell

The following example transmits one RGB pixel and scales it over an 8 × 16 cell. The terminal uses the most recent pixel metrics, or one pixel per axis if none are available.

```rust
use ratty_vt::Terminal;

let mut term = Terminal::new(10, 4, 100).unwrap();
assert!(term.resize_with_pixels(10, 4, 8, 16));
term.set_image_limit(4 << 20);
let data = b"\x1b_Ga=T,i=7,f=24,s=1,v=1,c=1,r=1,C=1;/wAA\x1b\\";
assert_eq!(term.feed(data), data.len());
assert_eq!(term.image(7).unwrap().pixels(), [255, 0, 0, 255]);

let mut surface = vec![0; 80 * 64 * 4];
assert!(term.paint_images(80, 64, &mut surface, i32::MIN..=i32::MAX));
assert_eq!(&surface[..4], &[255, 0, 0, 255]);
assert_eq!(&surface[32..36], &[0, 0, 0, 0]);
```

In a PTY loop handle short writes and drain replies as described in the [host guide](HOST.md). Supply a cleared surface or a fresh background on each repaint. Reusing the previous output can accumulate translucent layers. Call `paint_images` with disjoint inclusive z ranges to interleave images with backgrounds and text. The host owns glyph rendering and display timing.

## Layout and lifetime

- `image(id)` borrows the current frame on the active screen. Pixels are row-major straight-alpha RGBA8.
- `placements()` returns the stored rectangles in z order. Inspect `visible` before drawing. A placement can start above the viewport and still intersect it. Virtual placements describe a template.
- `image_tiles()` expands virtual placements at U+10EEEE cells. Foreground color encodes the low image ID bits and underline color selects a placement. Combining marks supply row, column, and high image ID bits. Adjacent placeholders can inherit coordinates. Apply each tile's optional single-cell clip in viewport coordinates. Suppress the placeholder glyph when drawing text.
- `paint_images` clips the rectangles, samples the source with nearest-neighbor scaling, and blends into the supplied RGBA8 surface. A false result indicates invalid dimensions or buffer size.
- `tick_images(elapsed_ms)` advances animations on the active screen. Pass elapsed milliseconds once per update. A changed frame marks the viewport dirty. Checkpoints preserve playback progress without storing a wall clock.

An ordinary placement follows an annotated cell through scrolling and reflow. A relative placement uses an earlier visible parent and signed offsets. The primary and alternate screens have separate image stores. Erasing a text line preserves its pins. Erasing the entire display clears the active store. Erasing history removes detached placements and retains image data. Use Kitty deletion commands to remove placements or release unreferenced images explicitly.

## Protocol support

The [Kitty protocol](https://sw.kovidgoyal.net/kitty/graphics-protocol/) engine accepts direct Base64 transmissions, multipart transfers, zlib, RGB24, RGBA32, PNG, queries, transmit-and-display, placement, deletion, frame edits, composition, and playback controls. It handles explicit IDs, image numbers, placement IDs, quiet replies, crops, offsets, cell sizing, z order, virtual placement, and parent-relative placement. PNG decoding includes palettes, transparency, all five row filters, 16-bit samples, and Adam7. The standalone `graphics::Bitmap` constructors accept raw pixels, PNG files, or Sixel bodies and a decoded byte limit.

For file, temporary file, or shared memory media, use `feed_with_images(bytes, sources)`. Each `graphics::Source` specifies a `Medium`, an exact byte name, and a borrowed slice. Ratty resolves only sources authorized for the call that consumes the packet terminator. It applies the requested offset and byte count to that slice. The normal `feed` call supplies an empty list. Ratty never opens, maps, or removes a resource named in terminal output. The host controls access, cleanup, and any temporary file lifetime. Never use an incoming path directly as authorization.

The [Sixel decoder](https://vt100.net/docs/vt3xx-gp/chapter14.html) accepts a numeric DCS header followed by q, up to 256 palette registers, RGB and DEC HLS definitions, repeats, raster dimensions, transparent backgrounds, overprinting, and six-row bands. The built-in path places the result at the cursor. It uses square pixels, an initial 16-color palette, and black for an opaque background. Device-specific aspect ratios, palette persistence across packets, and printer controls are outside this profile.

## Limits and verification

Each screen retains up to 1,024 images and 4,096 placements. An image can contain up to 1,024 frames. All decoded frames count against the per-screen budget, capped at 64 MiB. New images evict unplaced images first, then older images. Frame appends fail when out of space. Each axis is limited to 16,384 pixels. Built-in graphics packets allow 8 MiB each. The assembled transfer has a separate 64 MiB limit. The compositor accepts up to 64 MiB of output. These limits do not bound total process memory. Decoder scratch space, placement lists, history, and [snapshots](SNAPSHOT.md) require additional storage.

[Graphics differential tests](bench/test_graphics.py) compare replies, terminal frames, decoded bytes, and placement geometry with libghostty-vt 1.0.0 using an independent libpng callback. They restore Ratty between steps. [Native tests](vt/src/graphics/tests.rs) also cover Sixel, external media, alpha blending, virtual tiles, animation timing, and resource limits. The reference comparison does not cover every malformed packet, host policy, animation schedule, relative placement graph, or final rendered surface.
