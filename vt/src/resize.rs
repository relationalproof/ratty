//! Rebuild physical rows without converting the screen to plain text.
use super::{Cell, CellKind, Color, Cursor, Event, Grid, Row, SpareRow, Terminal};
use std::collections::VecDeque;

#[derive(Clone, Copy)]
struct Size {
    old_cols: u16,
    cols: u16,
    rows: u16,
    limit: usize,
    page: usize,
}

// Absolute row indices keep cursor tracking independent of history eviction.
struct Layout {
    size: Size,
    lines: VecDeque<Row>,
    count: usize,
    continued: bool,
    current: Row,
    x: usize,
}

impl Layout {
    fn append(&mut self, row: Row) {
        let rows = self.size.rows as u64;
        let limit = self.size.limit as u64;
        let page = self.size.page as u64;
        let kept = self.lines.len() as u64;
        assert!(rows > 0 && page > 0 && limit <= super::MAX_CELLS as u64 - rows);
        assert!(kept <= rows + limit);
        let (evict, retained) = wrap::retain_row(kept, rows, limit, page);
        assert!(evict <= kept);
        if let Some(victim) = wrap::append_reflow(&mut self.lines, evict as usize, row) {
            self.continued = victim.wrapped;
        }
        debug_assert_eq!(self.lines.len(), retained as usize);
        self.count += 1;
    }

    fn push(&mut self, wrapped: bool) {
        self.current.wrapped = wrapped;
        let next = Row::new(self.size.cols, Color::Default);
        let row = std::mem::replace(&mut self.current, next);
        self.append(row);
        self.x = 0;
    }

    // Skip old margin padding. A wide pair moves together, with new padding
    // only if the destination has exactly one column left.
    fn place(&mut self, cell: &Cell) -> bool {
        let cols = self.size.cols as usize;
        if self.x == cols {
            self.push(true);
        }
        if cell.kind != CellKind::Wide {
            return true;
        }
        let x = self.x as u16;
        assert!(x < self.size.cols);
        let (pad, head, retain) = wrap::wide_placement(x, self.size.cols);
        if pad {
            self.current.cells[self.x] = Cell {
                annotation: super::Annotation::default(),
                kind: CellKind::Padding,
                text: String::new(),
                style: super::Style::plain(),
            };
            self.push(true);
        }
        self.x = head as usize;
        retain
    }
}

fn adjust(c: &mut Cursor, absolute: usize, first: usize, size: Size) {
    if wrap::clipped_anchor(absolute as u64, first as u64) {
        c.x = 0;
    }
    assert!(size.rows > 0);
    c.y = wrap::resize_row(absolute as u64, first as u64, size.rows as u64) as u16;
    // An in-bounds column only needs adjustment if a wrap is pending.
    if wrap::steady_column(c.x, size.cols, c.pending as u16) {
        return;
    }
    assert!(size.cols > 0);
    let (x, pending) = wrap::resize_column(c.x, size.cols, c.pending);
    c.x = x;
    c.pending = pending;
}

fn adjust_saved(c: &mut Cursor, absolute: usize, first: usize, size: Size) {
    // Ghostty resets a saved position that scrolled above the viewport.
    // The live cursor still applies delayed wrap to its clipped column.
    if wrap::clipped_anchor(absolute as u64, first as u64) {
        c.pending = false;
    }
    adjust(c, absolute, first, size);
}

// A screen without history can reuse at most 64 rows and 16,384
// compact codes. Release expanded annotations and old style tables here.
// A width reduction may have left a larger backing allocation behind.
fn recycled_blank(mut row: Row, trimmed: bool) -> Option<SpareRow> {
    let storage = &mut row.cells.storage;
    if !wrap::tight_row(storage.codes.capacity() as u64, storage.codes.len() as u64) {
        return None;
    }
    if wrap::spare_reset(
        trimmed as u64, storage.palette.len() as u64, storage.expanded.get().is_some() as u64,
    ) {
        row.cells.reset(Color::Default);
        row.wrapped = false;
    }
    row.cells.storage.palette = Vec::new();
    Some(SpareRow { row, blank: true })
}

fn shrink_without_history(grid: &mut Grid, cols: u16, retained: usize, moved: usize) {
    let pool = &mut grid.spare;
    let capacity = 64.min(16384 / cols as u64);
    let free = wrap::spare_slots(capacity, 0, pool.len() as u64) as usize;
    pool.extend(grid.rows.drain(retained..).take(free).filter_map(|row| recycled_blank(row, true)));
    if moved != 0 {
        grid.continued = grid.rows[moved - 1].wrapped;
        let free = wrap::spare_slots(capacity, 0, pool.len() as u64) as usize;
        pool.extend(grid.rows.drain(..moved).take(free).filter_map(|row| recycled_blank(row, false)));
    }
}

// A direct transfer keeps the existing allocations and leaves the pen at
// the bottom. No rows are evicted, so the new history length is the origin
// for translating a saved cursor, including one on a hidden screen.
#[inline]
fn shift_height(
    grid: &mut Grid,
    history: &mut VecDeque<Row>,
    cursor: &mut Cursor,
    saved: Option<&mut Cursor>,
    size: Size,
) -> bool {
    let rows = size.rows as usize;
    let old_rows = grid.rows.len();
    let previous = history.len();
    if !wrap::bottom_anchor(cursor.y as u32, old_rows as u32)
        || !wrap::direct_wrap(cursor.pending as u32, cursor.x as u32, size.cols as u32)
    {
        return false;
    }
    if wrap::height_growth(old_rows as u64, rows as u64, previous as u64) {
        // The terminal cell budget bounds history and both viewport heights.
        let start = wrap::growth_origin(previous as u32, old_rows as u32, rows as u32) as usize;
        // A host dragging a border often moves a single row per event.
        // Avoid constructing a splice and two drains for that transfer.
        if wrap::one_more_row(start as u64, previous as u64) {
            grid.rows.insert(0, history.pop_back().unwrap());
        } else if wrap::bulk_growth(old_rows as u64, rows as u64) {
            // At least half of the new viewport comes from history.
            // Pop newest first. Reversing the old viewport before the
            // combined sequence keeps its original display order.
            grid.rows.reserve(rows - old_rows);
            while history.len() > start {
                grid.rows.push(history.pop_back().unwrap());
            }
            grid.rows[..old_rows].reverse();
            grid.rows.reverse();
        } else {
            grid.rows.splice(..0, history.drain(start..));
        }
    } else if grid.spare.is_empty()
        && wrap::height_shrink(old_rows as u64, rows as u64, (size.limit - previous) as u64)
    {
        if wrap::one_more_row(rows as u64, old_rows as u64) {
            history.push_back(grid.rows.remove(0));
        } else {
            let moved = wrap::shrink_count(old_rows as u32, rows as u32) as usize;
            history.reserve(moved);
            for row in grid.rows.drain(..moved) {
                history.push_back(row);
            }
        }
    } else {
        return false;
    }
    cursor.y = size.rows - 1;
    if let Some(saved) = saved {
        adjust_saved(saved, previous + saved.y as usize, history.len(), size);
    }
    true
}

// Trimming blank rows, evicting history, and recycling storage require
// the full transfer calculation.
#[inline(never)]
fn reconcile_height(
    grid: &mut Grid,
    history: &mut VecDeque<Row>,
    cursor: &mut Cursor,
    saved: Option<&mut Cursor>,
    size: Size,
) {
    let rows = size.rows as usize;
    let old_rows = grid.rows.len();
    let previous = history.len();
    let mut first = previous;
    let active = previous + cursor.y as usize;
    if rows < old_rows {
        let mut retained = old_rows;
        let floor = wrap::trim_floor(size.rows, cursor.y) as usize;
        while retained > floor {
            let row = &grid.rows[retained - 1];
            if row.wrapped || !row.cells.trimmable() {
                break;
            }
            retained -= 1;
        }
        // MAX_CELLS bounds the history count. Both heights fit in u16.
        first = wrap::height_boundary(previous as u32, retained as u32, rows as u32) as usize;
        let moved = first - previous;
        if size.limit == 0 {
            shrink_without_history(grid, size.cols, retained, moved);
        } else if wrap::reconcile_spares(
            retained as u64, old_rows as u64, grid.spare.len() as u64,
        ) {
            // A screen with scrollback shares its unused history budget.
            let pool = &mut grid.spare;
            let free = wrap::spare_slots(size.limit as u64, first as u64, pool.len() as u64);
            pool.truncate(size.limit.saturating_sub(first));
            let reuse = wrap::reusable_rows(old_rows as u64, retained as u64, free) as usize;
            if reuse != 0 {
                pool.extend(grid.rows.drain(old_rows - reuse..).map(|row| {
                    let blank = wrap::compact_spare(
                        row.cells.storage.palette.len() as u64,
                        row.cells.storage.expanded.get().is_some() as u64,
                    );
                    SpareRow { row, blank }
                }));
            }
            grid.rows.truncate(retained);
        }
        if wrap::retain_history(moved as u64, size.limit as u64) {
            // Evict whole pages before inserting rows. A large shrink can
            // discard the entire old history and part of the viewport.
            if first > size.limit {
                let drop = (first - size.limit).div_ceil(size.page) * size.page;
                assert!(drop <= first);
                let (retired, skipped) =
                    wrap::height_eviction(previous as u64, moved as u64, drop as u64);
                let skip = skipped as usize;
                grid.continued = if skip == 0 {
                    history[drop - 1].wrapped
                } else {
                    grid.rows[skip - 1].wrapped
                };
                let count = retired as usize;
                assert!(count <= history.len());
                wrap::evict_rows(history, count);
                history.extend(grid.rows.drain(..moved).skip(skip));
            } else {
                history.extend(grid.rows.drain(..moved));
            }
        }
    } else {
        let mut remaining = first as u64;
        let pull = wrap::height_pull(
            &mut remaining,
            (rows - old_rows) as u64,
            (cursor.y as usize + 1 == old_rows) as u8,
        ) as usize;
        if pull != 0 {
            first = remaining as usize;
            // The exact-size drain lets splice move the retained rows only once.
            grid.rows.reserve(rows - old_rows);
            grid.rows.splice(..0, history.drain(first..));
        }
        if pull < rows - old_rows {
            if !grid.spare.is_empty() {
                let pool = &mut grid.spare;
                let count = wrap::pool_reuse(
                    pool.len() as u64, grid.rows.len() as u64, rows as u64,
                ) as usize;
                grid.rows.extend(pool.drain(pool.len() - count..).rev().map(|slot| {
                    let mut row = slot.row;
                    if !slot.blank {
                        row.cells.reset(Color::Default);
                        row.wrapped = false;
                    }
                    row
                }));
            }
            grid.rows.resize_with(rows, || Row::new(size.cols, Color::Default));
        }
    }
    // A cursor on the last retained row stays at the bottom when
    // every new row came from history. No horizontal adjustment is
    // needed for an ordinary in-bounds cursor at the same width.
    if !cursor.pending && active + 1 == first + rows {
        cursor.y = size.rows - 1;
    } else {
        adjust(cursor, active, first, size);
    }
    if let Some(saved) = saved {
        adjust_saved(saved, previous + saved.y as usize, first, size);
    }
}

// Keep the direct transfer in the active resize path. The two larger
// fallback operations are out of line.
#[inline(always)]
fn rebuild(
    grid: &mut Grid,
    history: &mut VecDeque<Row>,
    cursor: &mut Cursor,
    saved: &mut Cursor,
    keep_saved: bool,
    size: Size,
    reflow: bool,
) {
    if size.old_cols == size.cols {
        let mut tracked = keep_saved.then_some(saved);
        if !shift_height(grid, history, cursor, tracked.as_deref_mut(), size) {
            reconcile_height(grid, history, cursor, tracked, size);
        }
    } else {
        grid.spare.clear();
        change_width(grid, history, cursor, saved, size, reflow);
    }
}

fn change_width(
    grid: &mut Grid,
    history: &mut VecDeque<Row>,
    cursor: &mut Cursor,
    saved: &mut Cursor,
    size: Size,
    reflow: bool,
) {
    let old_rows = grid.rows.len();
    let old_cols = size.old_cols as usize;
    let cols = size.cols as usize;
    let rows = size.rows as usize;
    let (cx, sx) = (cursor.x as usize, saved.x as usize);
    let history_len = history.len();
    let active = history_len + cursor.y as usize;
    let saved_row = history_len + saved.y as usize;
    let mut anchors = [active, saved_row];
    let mut last = old_rows - 1;
    // Shrink from the bottom before scrolling content off the top. A
    // background alone protects a row during reflow, but not when removing
    // a physical row. Never trim more colored rows than the height delta.
    while last > cursor.y as usize && !grid.rows[last].wrapped {
        // Without reflow the width changes first. Text entirely beyond
        // the new right edge cannot keep an otherwise empty row alive.
        if !reflow && wrap::trim_outside(old_cols as u64, cols as u64, last as u64, rows as u64) {
            grid.rows[last].cells.resize(cols);
        }
        let cells = &grid.rows[last].cells;
        let discard = if last >= rows {
            cells.trimmable()
        } else {
            cells.content_len() == 0
        };
        if !discard {
            break;
        }
        last -= 1;
    }
    // A width-only resize of independent hard lines needs no new row
    // containers. Check the entire suffix before mutating any row. A saved
    // cursor beyond the new margin can itself cause a wrap.
    if wrap::complete_height(old_rows as u64, rows as u64, last as u64)
        && history_len <= size.limit
        && reflow
        && !grid.continued
        && wrap::anchors_fit(cursor.x, saved.x, size.cols)
        && history
            .iter()
            .chain(grid.rows.iter())
            .all(|r| !r.wrapped && (cols > old_cols
                || wrap::retained_line(r.cells.content_len() as u64, cols as u64)))
    {
        for row in history.iter_mut().chain(grid.rows.iter_mut()) {
            row.cells.resize(cols);
        }
        adjust(cursor, active, history_len, size);
        adjust_saved(saved, saved_row, history_len, size);
        return;
    }
    let mut out = Layout {
        size,
        lines: VecDeque::with_capacity(wrap::reflow_capacity(
            (history_len + last + 1) as u64, size.limit as u64, rows as u64,
        ) as usize),
        count: 0,
        continued: grid.continued && !reflow,
        x: 0,
        current: Row::new(size.cols, Color::Default),
    };

    // A narrower grid uses the new height during wrapping. A wider grid
    // unwraps at the old height before applying the vertical resize.
    let height = wrap::reflow_height(old_rows as u32, rows as u32, (cols < old_cols) as u32) as usize;
    // Trimming trailing blank rows changes how much material we copy, but
    // those rows still count when locating the old viewport. Only a height
    // reduction before narrowing can push its top into the active rows.
    let extent = if cols < old_cols {
        wrap::source_rows(old_rows as u32, rows as u32, (last + 1) as u32) as usize
    } else {
        old_rows
    };
    let old_top = wrap::reflow_top((history_len + extent) as u64, height as u64);
    let before = history
        .iter()
        .chain(grid.rows.iter())
        .take(active)
        .skip(wrap::reflow_skip(old_top, 0) as usize)
        .filter(|r| r.wrapped)
        .count()
        + (old_top == 0 && grid.continued) as usize;
    let last_source = history_len + last;
    for (y, mut row) in history
        .drain(..)
        .chain(grid.rows.drain(..=last))
        .enumerate()
    {
        if !reflow {
            row.cells.resize(cols);
            row.wrapped &= cols <= old_cols;
            out.append(row);
            continue;
        }
        let content = if row.wrapped {
            old_cols
        } else {
            row.cells.content_len()
        };
        // A saved position in trailing blanks clips to the space left on
        // this destination row. A live cursor can extend the logical line.
        let sx = if y == saved_row && wrap::pin_in_blanks(sx as u64, content as u64) {
            let start = wrap::reflow_offset(out.x as u32, cols as u32) as usize;
            let clipped = wrap::saved_blank(sx as u32, (cols - start) as u32) as usize;
            saved.x = clipped as u16;
            clipped
        } else {
            sx
        };
        let end = if y == active || y == saved_row {
            wrap::reflow_extent(
                content as u16,
                if y == active { cursor.x + 1 } else { 0 },
                if y == saved_row { saved.x + 1 } else { 0 },
            ) as usize
        } else {
            content
        };
        // Reuse a complete hard line when neither edge needs wrapping.
        if !row.wrapped && wrap::reflow_inline(out.x as u16, end as u16, size.cols) {
            if y == active {
                anchors[0] = out.count;
            }
            if y == saved_row {
                anchors[1] = out.count;
            }
            row.cells.resize(cols);
            out.append(row);
            continue;
        }
        let mut offset = 0;
        while offset < end {
            if out.x == cols {
                out.push(true);
            }
            let remaining = (end - offset) as u16;
            let free = wrap::reflow_free(size.cols, out.x as u16);
            assert!(remaining > 0 && free > 0);
            let n = wrap::reflow_span(remaining, free) as usize;
            if !out.current.cells.copy_run(out.x, &row.cells, offset, n) {
                break;
            }
            let next = wrap::reflow_advance(offset as u16, n as u16, end as u16) as usize;
            let range = offset..next;
            let translate = |x: usize| {
                let src = offset as u16;
                let dst = out.x as u16;
                let left = x as u16;
                let right = (next - 1) as u16;
                assert!(src <= left && left <= right);
                assert!(dst as u32 + ((right - src) as u32) < 65535);
                wrap::reflow_pair(src, dst, left, right).0
            };
            if y == active && range.contains(&cx) {
                anchors[0] = out.count;
                cursor.x = translate(cx);
            }
            if y == saved_row && range.contains(&sx) {
                anchors[1] = out.count;
                saved.x = translate(sx);
            }
            offset = next;
            out.x += n;
        }
        // Indexing the source materializes its cells. Avoid it entirely
        // when the compact loop consumed the row.
        for x in offset..end {
            let cell = &row.cells[x];
            if cell.kind == CellKind::Padding || (cols == 1 && cell.kind == CellKind::Tail) {
                continue;
            }
            let retain = out.place(cell);
            if y == active && x == cx {
                anchors[0] = out.count;
                cursor.x = out.x as u16;
            }
            if y == saved_row && x == sx {
                anchors[1] = out.count;
                saved.x = out.x as u16;
            }
            if retain {
                out.current.cells[out.x] = cell.clone();
            }
            out.x += 1;
        }
        if !row.wrapped || y == last_source {
            out.push(false);
        }
    }

    let mut minimum = rows;
    if reflow {
        let top = wrap::reflow_top(out.count as u64, height as u64) as usize;
        let start = out.count - out.lines.len();
        let after = out
            .lines
            .iter()
            .take(anchors[0].saturating_sub(start))
            .skip(wrap::reflow_skip(top as u64, start as u64) as usize)
            .filter(|r| r.wrapped)
            .count()
            + (top == start && out.continued) as usize;
        // New continuations above the cursor consume spare rows below it.
        let spare = wrap::reflow_spare(
            height as u64,
            cursor.y as u64,
            before as u64,
            after as u64,
        ) as usize;
        if anchors[0] >= top {
            // Both the original cell budget and the physical height fit in u32.
            let extent = wrap::reflow_target(
                u32::try_from(anchors[0]).unwrap(), u32::try_from(spare).unwrap(),
            );
            let total = wrap::reflow_floor(out.count as u64, height as u64, extent);
            let count = out.count as u64;
            let height = height as u16;
            assert!(total >= count && total >= height as u64);
            assert!(total <= u64::MAX - u16::MAX as u64);
            minimum = wrap::reflow_rows(
                count,
                total,
                height,
                size.rows,
                cursor.y as usize + 1 == old_rows,
            ) as usize;
        }
    } else if rows > old_rows && cursor.y as usize + 1 < old_rows {
        minimum += history_len;
    }
    while out.count < minimum {
        out.push(false);
    }
    let emitted = out.count as u64;
    let kept = out.lines.len() as u64;
    let height = rows as u64;
    assert!(height <= kept && kept <= emitted);
    let (first, old) = wrap::reflow_split(emitted, kept, height);
    let first = first as usize;
    adjust(cursor, anchors[0], first, size);
    adjust_saved(saved, anchors[1], first, size);
    grid.continued = out.continued;
    assert!(old <= kept);
    grid.rows = Vec::from(wrap::partition_rows(&mut out.lines, old as usize));
    *history = out.lines;
}

impl Terminal {
    pub fn dimensions(&self) -> (u16, u16) {
        (self.cols, self.rows)
    }

    /// Resize using the previous cell metrics, or zero before the first report.
    pub fn resize(&mut self, cols: u16, rows: u16) -> bool {
        let (width, height, _) = self.metrics.unwrap_or((0, 0, self.cols));
        self.resize_with_pixels(cols, rows, width, height)
    }

    /// Reject invalid dimensions or insufficient event capacity without changing
    /// state. A host can drain events and retry after queue pressure.
    #[inline(never)]
    pub fn resize_with_pixels(&mut self, cols: u16, rows: u16, width: u32, height: u32) -> bool {
        let mut sync = false;
        let mut report = false;
        for &mode in &self.modes {
            sync |= mode == 2026;
            report |= mode == 2048;
        }
        if !wrap::queue_fits(self.events.len() as u64, sync as u64 + report as u64) {
            return false;
        }
        // Commit a new budget only after all fallible admission checks.
        if cols == self.cols {
            if !self.budget.fits(rows) {
                return false;
            }
        } else {
            let budget = self.budget.resized(cols);
            if !budget.fits(rows) {
                return false;
            }
            self.budget = budget;
        }
        // A metrics-only resize can change image projections too.
        if let Some(engine) = &mut self.rasters {
            engine.invalidate();
        }
        self.reshape(cols, rows);
        self.metrics = Some((width, height, cols));
        if sync {
            self.modes.retain(|&m| m != 2026);
            self.events.push(Event::SynchronizedOutput(false));
        }
        if report {
            self.size_report(48);
        }
        true
    }

    // A DECCOLM command changes the grid without a host resize notification.
    pub(super) fn column_mode(&mut self, wide: bool) {
        if !self.modes.contains(&40) {
            self.set_private(3, false);
            return;
        }
        let cols = if wide { 132 } else { 80 };
        let budget = self.budget.resized(cols);
        if !budget.fits(self.rows) {
            return;
        }
        self.set_private(3, wide);
        self.budget = budget;
        self.reshape(cols, self.rows);
        for row in &mut self.grid.rows {
            row.cells.reset(self.style.bg);
            row.wrapped = false;
        }
        self.dirty.reset(self.rows);
        self.cursor.x = if self.origin { self.left_margin } else { 0 };
        self.cursor.y = if self.origin { self.top } else { 0 };
        self.cursor.pending = false;
    }

    fn reshape(&mut self, cols: u16, rows: u16) {
        if (cols, rows) != (self.cols, self.rows) {
            // Reflow can move primary rows even when the alternate screen is active.
            self.history_added = None;
            let size = Size {
                old_cols: self.cols,
                cols,
                rows,
                limit: self.budget.limit(),
                page: self.budget.page_rows,
            };
            let alt = self.is_alternate();
            if alt || self.inactive_alt.is_some() {
                self.reshape_hidden(size);
            }
            let active = if alt { Size { limit: 0, ..size } } else { size };
            rebuild(
                &mut self.grid,
                &mut self.history,
                &mut self.cursor,
                &mut self.saved,
                self.saved_valid,
                active,
                !alt && self.autowrap,
            );
            if !self.saved_valid {
                self.saved.x = 0;
                self.saved.y = 0;
                self.saved.pending = false;
            }
            if cols != self.cols {
                self.tabs = (0..cols).map(|x| x % 8 == 0).collect();
            }
            self.cols = cols;
            self.rows = rows;

            self.left_margin = 0;
            self.right_margin = cols - 1;
            self.top = 0;
            self.bottom = rows - 1;
            self.dirty.reset(self.rows);
        }
    }

    #[inline(never)]
    fn reshape_hidden(&mut self, size: Size) {
        // Hidden screens retain their saved coordinates in snapshots.
        // Only the active screen resets an unused save slot below.
        if let Some(hidden) = &mut self.inactive_alt {
            rebuild(
                &mut hidden.grid,
                &mut hidden.history,
                &mut hidden.cursor,
                &mut hidden.saved,
                true,
                Size { limit: 0, ..size },
                false,
            );
        }
        if let Some(primary) = &mut self.primary {
            rebuild(
                &mut primary.grid,
                &mut primary.history,
                &mut primary.cursor,
                &mut primary.saved,
                true,
                size,
                primary.autowrap,
            );
        }
    }

    pub(super) fn size_report(&mut self, op: u16) {
        let Some((w, h, c)) = self.metrics else {
            return;
        };
        let r = self.rows;
        let px = w as u64 * c as u64;
        let py = h as u64 * r as u64;
        let reply = match op {
            14 => format!("\x1b[4;{py};{px}t"),
            16 => format!("\x1b[6;{h};{w}t"),
            18 => format!("\x1b[8;{r};{c}t"),
            48 => format!("\x1b[48;{r};{c};{py};{px}t"),
            _ => return,
        };
        self.events.push(Event::PtyWrite(reply.into_bytes()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growing_across_the_halfway_point_preserves_each_physical_row() {
        for old in [1, 2, 3, 8, 17] {
            for rows in [2 * old - 1, 2 * old, 2 * old + 1, old + 48] {
                let mut t = Terminal::new(8, old, 128).unwrap();
                for i in 0..80 {
                    t.feed(format!("{i:02}界\r\n").as_bytes());
                }
                let before: Vec<_> = t.history().iter().chain(t.viewport()).cloned().collect();
                for height in [rows, old, rows] {
                    assert!(t.resize(8, height));
                    let split = before.len() - height as usize;
                    assert!(t.history().iter().eq(before[..split].iter()));
                    assert_eq!(t.viewport(), &before[split..]);
                    assert_eq!(t.cursor().y, height - 1);
                }
            }
        }
    }

    #[test]
    fn bulk_transfers_across_a_wrapped_history_preserve_row_storage() {
        let mut t = Terminal::new(8, 16, 256).unwrap();
        for i in 0..100 {
            t.feed(format!("{i:02}界\r\n").as_bytes());
        }
        // Put the tail of the deque on both sides of the allocation boundary.
        let turns = t.history.capacity() - t.history.len() + 5;
        for _ in 0..turns {
            let row = t.history.pop_front().unwrap();
            t.history.push_back(row);
        }
        assert_eq!(t.history.as_slices().1.len(), 5);
        let before: Vec<_> = t.history.iter().chain(t.viewport()).cloned().collect();
        let storage: Vec<_> = t.history.iter().chain(t.viewport())
            .map(|r| r.cells.storage.codes.as_ptr()).collect();
        for rows in [40, 26, 16, 32, 16, 41, 16] {
            assert!(t.resize(8, rows));
            assert_eq!(t.history.len(), before.len() - rows as usize);
            assert_eq!(t.cursor().y, rows - 1);
            assert!(t.history.iter().chain(t.viewport()).eq(before.iter()));
            let after: Vec<_> = t.history.iter().chain(t.viewport())
                .map(|r| r.cells.storage.codes.as_ptr()).collect();
            assert_eq!(storage, after);
        }
    }

    #[test]
    fn border_drags_preserve_order_across_history_and_damage_boundaries() {
        for height in [2, 26, 64, 65, 128] {
            for limit in [0, 1, 8, 256] {
                let mut t = Terminal::new(6, height, limit).unwrap();
                for n in 0..height + 3 {
                    t.feed(format!("{n:03}界\r\n").as_bytes());
                }
                let mut full = Terminal::restore(&t.snapshot().unwrap()).unwrap();
                for rows in [height - 1, height, height + 1, height] {
                    let size = Size { old_cols: 6, cols: 6, rows, limit, page: 1 };
                    reconcile_height(&mut full.grid, &mut full.history, &mut full.cursor, None, size);
                    assert!(t.resize(6, rows));
                    assert_eq!(t.cursor, full.cursor);
                    assert_eq!(t.grid, full.grid);
                    assert_eq!(t.history, full.history);
                    assert_eq!(t.take_dirty_rows(), (0..rows).collect::<Vec<_>>());
                }
            }
        }
    }

    #[test]
    fn direct_transfers_match_full_reconciliation_for_every_saved_row() {
        for (old, rows) in [(12, 4), (12, 18), (12, 1), (12, 11), (12, 13)] {
            for y in 0..old {
                for col in [1, 7, 8] {
                    let mut t = Terminal::new(8, old, 128).unwrap();
                    t.feed("界xy\r\n".repeat(40).as_bytes());
                    t.feed(format!("\x1b[{};{col}HX\x1b7\x1b[{old};8HY", y + 1).as_bytes());
                    let mut full = Terminal::restore(&t.snapshot().unwrap()).unwrap();
                    let size = Size { old_cols: 8, cols: 8, rows, limit: 128, page: 1 };
                    assert!(shift_height(
                        &mut t.grid, &mut t.history, &mut t.cursor, Some(&mut t.saved), size,
                    ));
                    reconcile_height(
                        &mut full.grid, &mut full.history, &mut full.cursor, Some(&mut full.saved), size,
                    );
                    assert_eq!(t.cursor, full.cursor);
                    assert_eq!(t.saved, full.saved);
                    assert_eq!(t.grid, full.grid);
                    assert_eq!(t.history, full.history);
                }
            }
        }
    }
}

#[cfg(test)]
#[test]
fn clipped_saved_wrap_starts_at_the_new_origin() {
    for width in [1, 2, 4, 8] {
        for cols in [1, 2, 4, 8] {
            let mut t = Terminal::new(width, 4, 128).unwrap();
            t.feed(&vec![b'X'; width as usize]);
            t.feed(b"\x1b7\x1b[4;1H");
            assert!(t.resize(cols, 1));
            t.feed(b"\x1b8");
            assert_eq!((t.cursor.x, t.cursor.y, t.cursor.pending), (0, 0, false));
            let history = t.history().len();
            t.feed(b"Y");
            assert_eq!(t.history().len(), history);
            assert_eq!(t.grid[0].cells[0].text, "Y");
        }
    }
}

#[cfg(test)]
#[test]
fn height_only_resize_respects_existing_capacity_and_event_limits() {
    let cols = 16;
    let limit = super::MAX_CELLS / cols as usize - 4;
    let mut t = Terminal::new(cols, 4, limit).unwrap();
    t.feed(b"abc\x1b[?2048h\x1b[?2026h");
    t.take_events();
    t.take_dirty_rows();
    t.feed(&[7; 255]);
    // The unchanged width cannot waive the two pending notification slots.
    assert!(!t.resize(cols, 3));
    assert_eq!(t.dimensions(), (cols, 4));
    assert_eq!(t.take_events().len(), 255);
    for (width, height) in [(cols, 0), (cols, 5), (cols + 1, 3)] {
        assert!(!t.resize(width, height));
        assert_eq!(t.dimensions(), (cols, 4));
        assert!(t.take_events().is_empty());
        assert!(t.take_dirty_rows().is_empty());
    }
    assert!(t.resize(cols, 3));
    assert_eq!(t.take_events().len(), 2);
    assert_eq!(t.take_dirty_rows(), vec![0, 1, 2]);
    assert!(t.resize(cols, 4));
    assert!(!t.resize(cols, 5));
    assert!(t.plain_text().starts_with("abc"));
}

#[cfg(test)]
#[test]
fn rejected_width_changes_leave_the_height_ceiling_and_reports_intact() {
    let mut t = Terminal::with_ghostty_history(80, 3, 1000).unwrap();
    t.feed(b"line\x1b[?2048h\x1b[?2026h");
    t.take_events();
    t.feed(&[7; 255]);
    let old = t.budget;
    assert!(!t.resize_with_pixels(132, 4, 12, 24));
    assert_eq!(t.budget, old);
    assert_eq!(t.take_events().len(), 255);
    assert!(!t.resize(1200, 4));
    assert_eq!(t.budget, old);
    assert!(t.resize_with_pixels(132, 4, 12, 24));
    assert_eq!(t.take_events().len(), 2);
    assert_eq!(t.budget, old.resized(132));
    let mut restored = Terminal::restore(&t.snapshot().unwrap()).unwrap();
    assert_eq!(restored.budget, t.budget);
    assert!(restored.resize(80, 3));
    assert_eq!(restored.budget, old);
}
