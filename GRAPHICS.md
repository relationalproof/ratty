# Rendering terminal images

Ratty starts with graphics disabled. Choose one mode per terminal. Switching modes clears the built-in image store. Both opt-ins survive a terminal reset, which drops all stored images and incomplete transfers.

- Call `set_image_limit(bytes_per_screen)` with a nonzero decoded pixel budget for the built-in engine. Drain `Event::PtyWrite` for Kitty replies. Pass zero to disable it.
- Call `set_graphics_host(true)` for [raw packets](HOST.md#kitty-clipboard-and-graphics) if the host supplies its own engine.

With the built-in decoder, a direct Kitty command takes effect on the ESC byte of the terminating ESC `\` pair. This includes replies, scrolling, and placement changes. A snapshot taken after that ESC records the result. The final backslash completes the terminator without repeating the command. Raw packet delivery and transfers from external media still wait for the backslash.

Send both cell dimensions with `resize_with_pixels` before placing Kitty graphics when possible. Without dimensions, Ratty stores the image and anchor. A placement with both `c` and `r` reserves those cells and can move the cursor immediately. Natural-size and single-axis requests occupy zero cells until the host supplies metrics. The first size report resolves the pixel geometry without moving the cursor again. Sixel keeps its one-pixel fallback.

Kitty offsets are limited to the last pixel of each known cell axis at insertion. A later resize preserves those stored offsets and limits their contribution to the new extents. Snapshots retain the stored offsets. A placement can be visible in cell coordinates while its pixel extent is empty. The CPU compositor skips empty rectangles.

## Paint a red cell

The following example transmits one RGB pixel and scales it over an 8 × 16 cell.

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

## Incremental repainting

Create one `ImageSurface` per retained z range. This example continues the red cell example. Each call returns disjoint rectangles in pixels. Upload just those regions from `pixels()`, using a row stride of four times the surface width.

```rust
use ratty_vt::graphics::ImageSurface;

let mut layer = ImageSurface::new(80, 64).unwrap();
assert_eq!(layer.repaint(&term, -10..=10).len(), 1);
assert!(layer.repaint(&term, -10..=10).is_empty());
let erase = b"\x1b_Ga=d,d=I,i=7\x1b\\";
assert_eq!(term.feed(erase), erase.len());
let changed = layer.repaint(&term, -10..=10);
assert_eq!((changed[0].width, changed[0].height), (8, 16));
assert_eq!(&layer.pixels()[..4], &[0, 0, 0, 0]);
```

The first call covers the entire transparent layer. Later calls compare ordered placements, clipping, and frame identity. The renderer clears both old and new bounds and replays every intersecting layer in z order. Overlapping regions merge before blending. More than 64 disjoint regions trigger a full update. When built-in graphics are enabled, a surface remembers the graphics state and z range of its last repaint. Repeating the call with the same state and range skips layout and returns no damage. Successful resizes, animation frame changes, and input that may affect an image invalidate the cached state. A standalone carriage return, an isolated cursor visibility change, or a printable ASCII edit confined to compact cells without virtual placeholders can preserve the cached image layer. The parser checks its current state and wrap position before reusing it. The [portable repaint comparison](TESTING.md#portable-repaint-batches) tests both unchanged layers and edits on a separate text row. Each surface observes changes independently. The cache identity is local to the graphics engine and never enters a snapshot. The first change after observation can allocate one small identity token. Further changes reuse it until the next observation. The surface keeps weak references to frame allocations so evicted image bytes can be freed.

For a fixed z range, use `surface.repaint_last(&terminal)` on subsequent frames. It checks the terminal revision without receiving another range. Before the first explicit selection it uses all layers. The selection belongs to the surface, survives switching terminals, and includes the current iterator state of the supplied range. An exhausted range stays empty. Call `repaint` again to change it.

Recreate the surface when the output dimensions change. Call `repaint` after feeding output, advancing animations, resizing, restoring, or changing z ranges. This API does not consume `take_dirty_rows()`. Composite the transparent result over the host background and repaint text separately. See the [paired measurements](bench/README.md#image-compositor-and-memory) for the timing boundary.

## Layout and lifetime

- `image(id)` borrows the current frame on the active screen. Pixels are row-major straight-alpha RGBA8.
- `placements()` returns the stored rectangles in z order. Inspect `visible` before drawing. A placement can start above the viewport and still intersect it. Virtual placements describe a template.
- `image_tiles()` expands virtual placements at U+10EEEE cells. Foreground color encodes the low image ID bits and underline color selects a placement. Combining marks supply row, column, and high image ID bits. Adjacent placeholders can inherit coordinates. Apply each tile's optional single-cell clip in viewport coordinates. Suppress the placeholder glyph when drawing text.
- `paint_images` clips the rectangles, samples the source with nearest-neighbor scaling, and blends into the supplied RGBA8 surface. For each clipped row it computes the first source column and fractional remainder once. Each step carries the remainder to the next column, preserving exact pixel selection even at fractional zoom. When several destination rows sample the same source row, the compositor compares their clipped backgrounds. It blends once for each group of identical backgrounds and copies only the resulting span. A false result indicates invalid dimensions or buffer size.
- When `p` is omitted or zero, each screen assigns its own automatic placement IDs, starting at zero and wrapping after the largest u32. Named placements and Sixel images do not advance the counter. A clear or deletion preserves the counter. A hard reset restarts it. The reported number can coincide with a named ID. Use an explicit nonzero `p` when a host needs to replace, delete, or select a specific placement by ID.
- Deleting frame zero or one promotes the next frame to the root. A request beyond the end deletes the last frame. After a deletion, tick with zero elapsed time to refresh the earliest deadline across all animations.
- Kitty playback counts completed loops independently of the limit. A state command resets this count, including when it repeats the current state. Changing only the limit retains progress. A finite animation parks at its limit until another command permits playback. See [snapshot negotiation](SNAPSHOT.md#migrating-between-releases) before handing off a session.
- Use `tick_images_with_delay(elapsed_ms)` to schedule a single timer for all placed animations. The first result tells the host whether any displayed frame changed. The second gives the earliest positive delay in milliseconds, or `None` when no timer is needed. Account for elapsed time before feeding playback controls, then pass zero to recompute the deadline. Use one tick method per update.
- `tick_images(elapsed_ms)` advances placed animations on the active screen. Call it with zero after placement, then pass elapsed milliseconds once per update. A new Kitty image starts with a zero-duration root. Appended frames default to 40 ms. Playback skips zero-duration frames and stops advancing if all durations are zero. A late update starts the next timed frame at that update. A changed frame marks the viewport dirty. Checkpoints retain the stored intervals and playback progress, including the 40 ms root of older images.

An ordinary placement follows an annotated cell through scrolling and reflow. A relative placement binds to its parent and applies signed offsets. An omitted parent placement ID selects the lowest named ID, falling back to the lowest automatic ID. The child keeps that specific parent even when a named placement with the same number appears later. Ratty rejects self-references, cycles, and new chains longer than eight links. Moving a parent moves descendants. Deleting the parent removes dependent placements. A virtual parent uses the minimum coordinates of its visible placeholder cells. The primary and alternate screens have separate image stores. Erasing a text line preserves its pins. Erasing the entire display clears the active store. Erasing history removes detached placements and retains image data. A visible delete skips unplaced data and virtual templates. Retransmitting an explicit image ID discards its previous placements at the first chunk. Numbered images take the lowest available positive ID. Anonymous Kitty IDs start at 2,147,483,647.

## Protocol support

The [Kitty protocol](https://sw.kovidgoyal.net/kitty/graphics-protocol/) engine accepts direct Base64 transmissions, multipart transfers, zlib, RGB24, RGBA32, PNG, queries, transmit-and-display, placement, deletion, frame edits, composition, and playback controls. It handles explicit IDs, image numbers, placement IDs, quiet replies, crops, offsets, cell sizing, z order, virtual placement, and parent-relative placement. PNG decoding includes palettes, transparency, all five row filters, 16-bit samples, and Adam7. The standalone `graphics::Bitmap` constructors accept raw pixels, PNG files, or Sixel bodies and a decoded byte limit.

For file, temporary file, or shared memory media, use `feed_with_images(bytes, sources)`. Each `graphics::Source` specifies a `Medium`, an exact byte name, and a borrowed slice. Ratty resolves only sources authorized for the call that consumes the packet terminator. It applies the requested offset and byte count to that slice. The normal `feed` call supplies an empty list. Ratty never opens, maps, or removes a resource named in terminal output. The host controls access, cleanup, and any temporary file lifetime. Never use an incoming path directly as authorization.

The [Sixel decoder](https://vt100.net/docs/vt3xx-gp/chapter14.html) accepts a numeric DCS header followed by q, up to 256 palette registers, RGB and DEC HLS definitions, repeats, raster dimensions, transparent backgrounds, overprinting, and six-row bands. The built-in path places the result at the cursor. The built-in engine uses square pixels and retains color registers across successful packets until reset or reconfiguration. Opaque background pixels use register zero. `Bitmap::from_sixel` starts with fresh defaults. Reuse a `graphics::SixelDecoder::default()` and call `decode(body, limit, true)` to apply the P1 or raster attribute aspect ratio to the vertical axis. The size limit applies to both the unscaled and scaled images. Printer controls and device-specific scrolling modes remain outside this profile.

## Limits and verification

Use `Terminal::image_usage()` to read the active screen's limit, decoded RGBA bytes, staged transfer bytes, image count, frame count, and placement count. The method returns `None` with the built-in engine disabled. Logical bytes charge every frame at full size even if storage is shared.

Each screen retains up to 1,024 images and 4,096 placements. An image can contain up to 1,024 frames. All decoded frames count against the per-screen budget, capped at 64 MiB. New images evict unplaced images first, then older images. Frame appends fail when out of space. Each axis is limited to 16,384 pixels. Built-in graphics packets allow 8 MiB each. The assembled transfer has a separate 64 MiB limit. The compositor accepts up to 64 MiB of output. These limits do not bound total process memory. Decoder scratch space, placement lists, history, and [snapshots](SNAPSHOT.md) require additional storage.

[Graphics differential tests](bench/test_graphics.py) feed libghostty-vt 1.0.0 with an independent libpng callback. A [Python compositor](bench/pixels.py) uses the reference pixels, cell offsets, and placement rectangles to compute the expected image under the same sampling and alpha policy. Each step compares the entire output of both Ratty renderers. [Sixel tests](bench/test_sixel.py) compare RGB and transparency with libsixel 1.10.5. [Native tests](vt/src/graphics/tests.rs) additionally cover virtual tiles, external media, animation timing, and resource limits. The comparisons cover controlled scenes. They do not verify Ghostty's GPU output, every placement graph, malformed input, or device-dependent behavior.
