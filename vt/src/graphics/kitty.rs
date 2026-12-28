//! Kitty direct transmission, query, placement, and deletion.
use super::{Bitmap, MAX_BYTES, Medium, Source, inflate, size};
use crate::{Event, Graphics, Terminal, clipboard};
use std::fmt::Write;

const INVALID: &str = "EINVAL: invalid data";
const MISSING: &str = "ENOENT: image not found";
const LARGE: &str = "EINVAL: dimensions too large";
const FORMAT: &str = "EINVAL: unsupported format";
const MEDIUM: &str = "EINVAL: unsupported medium";
const ZLIB: &str = "EINVAL: decompression failed";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Command(pub Vec<(u8, i64)>);

impl Command {
    pub fn parse(raw: &[u8]) -> Option<Self> {
        let mut cmd = Self::default();
        if raw.is_empty() {
            return Some(cmd);
        }
        for field in raw.split(|&b| b == b',') {
            let &[key, b'=', ref value @ ..] = field else {
                return None;
            };
            if !wrap::command_key(key as u16) {
                return None;
            }
            let n = match key {
                _ if wrap::literal_key(key as u64, value.len() as u64) => value[0] as i64,
                _ if wrap::signed_key(key as u16) => std::str::from_utf8(value).ok()?.parse::<i32>().ok()? as i64,
                _ => std::str::from_utf8(value).ok()?.parse::<u32>().ok()? as i64,
            };
            cmd.set(key, n);
        }
        Some(cmd)
    }
    pub fn set(&mut self, key: u8, n: i64) {
        if let Some(pair) = self.0.iter_mut().find(|(k, _)| *k == key) {
            pair.1 = n;
        } else {
            self.0.push((key, n));
        }
    }
    pub fn get(&self, key: u8) -> u32 {
        self.0
            .iter()
            .find(|(k, _)| *k == key)
            .map_or(0, |x| x.1 as u32)
    }
    pub fn byte(&self, key: u8, default: u8) -> u8 {
        let n = self.get(key);
        if n == 0 { default } else { n as u8 }
    }
    fn reply(&self, status: &str) -> Option<Event> {
        let (id, number, p, q) = (
            self.get(b'i'),
            self.get(b'I'),
            self.get(b'p'),
            self.get(b'q'),
        );
        if !wrap::named_image(id, number) || !wrap::kitty_reply(q, (status == "OK") as u32) {
            return None;
        }
        let mut s = String::from("\x1b_G");
        for (key, n) in [('i', id), ('I', number), ('p', p)] {
            if n != 0 {
                if s.len() > 3 {
                    s.push(',');
                }
                write!(s, "{key}={n}").unwrap();
            }
        }
        if wrap::reply_frame(self.byte(b'a', b't') as u32, self.get(b'r')) {
            write!(s, ",r={}", self.get(b'r')).unwrap();
        }
        Some(Event::PtyWrite(format!("{s};{status}\x1b\\").into_bytes()))
    }
    fn bitmap(&self, data: &[u8], limit: usize) -> Result<Bitmap> {
        let (width, height) = (self.get(b's'), self.get(b'v'));
        let format = wrap::kitty_format(self.get(b'f'));
        if format == 0 {
            return Err(FORMAT);
        }
        let raw = if format != 100 {
            if !wrap::raw_dimensions(width, height) {
                return Err("EINVAL: dimensions required");
            }
            size(width, height, limit).ok_or(LARGE)? / 4 * (format / 8) as usize
        } else {
            self.get(b'S') as usize
        };
        let inflated;
        let bytes = match self.get(b'o') {
            0 => data,
            122 if wrap::inflated_length(raw as u64) => {
                inflated = inflate(data, raw).ok_or(ZLIB)?;
                &inflated
            }
            _ => return Err(ZLIB),
        };
        let bytes = if wrap::raw_frame(format, self.get(b'a')) {
            &bytes[..bytes.len().min(raw)]
        } else {
            bytes
        };
        if format == 100 {
            Bitmap::from_png(bytes, limit).ok_or(FORMAT)
        } else {
            Bitmap::from_raw(width, height, (format / 8) as u8, bytes, limit).ok_or(INVALID)
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Image {
    pub id: u32,
    pub number: u32,
    pub frames: Vec<(Bitmap, u32)>,
    pub current: usize,
    pub elapsed: u32,
    pub state: u8,
    pub loops: u32,
    pub completed: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Placement {
    pub image: u32,
    pub pin: u32,
    pub cmd: Command,
    // Keep wire IDs intact for replies and explicit Q and p lookups.
    pub internal: u32,
    pub parent_internal: u32,
}

impl Placement {
    pub fn key(&self) -> (u32, u64) {
        (self.image, wrap::placement_rank(self.cmd.get(b'p'), self.internal))
    }

    pub fn parent(&self) -> (u32, u64) {
        (self.cmd.get(b'P'), wrap::placement_rank(self.cmd.get(b'Q'), self.parent_internal))
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Bank {
    pub images: Vec<Image>,
    pub placements: Vec<Placement>,
    pub pending: Option<(Command, Vec<u8>)>,
    pub next: u32,
    pub next_placement: u32,
    pub pin: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RasterData {
    pub limit: usize,
    pub banks: [Bank; 2],
    pub sixel: super::SixelDecoder,
}

// A static repaint only needs the revision. Keep it in the terminal so
// checking it does not require fetching the banks or the Sixel palette.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Engine {
    pub data: Box<RasterData>,
    // Surfaces retain only the identity of the last observed state. This
    // token has no semantic value and is never written to snapshots.
    pub(super) revision: std::sync::Arc<()>,
}

impl Engine {
    // Detach from any observing surfaces. Repeated writes between repaints
    // reuse the unique token, including when there is no renderer.
    pub(crate) fn invalidate(&mut self) {
        std::sync::Arc::make_mut(&mut self.revision);
    }

    pub fn new(limit: usize) -> Self {
        Self {
            data: Box::new(RasterData {
                limit: limit.min(MAX_BYTES),
                banks: Default::default(),
                sixel: Default::default(),
            }),
            revision: std::sync::Arc::new(()),
        }
    }
}

impl Bank {
    // A display erase or alternate screen clear retains the ID allocator.
    pub fn clear_screen(&mut self) {
        *self = Self { next_placement: self.next_placement, ..Self::default() };
    }

    pub fn allocate_placement(&mut self, cmd: &Command) -> u32 {
        // Sixel uses an empty command and has no Kitty placement identity.
        if !wrap::implicit_placement(cmd.0.len() as u64, cmd.get(b'p') as u64) {
            return 0;
        }
        let id = self.next_placement;
        self.next_placement = wrap::next_placement(id);
        id
    }

    pub fn needs_placement_ids(&self) -> bool {
        let mut next = 0;
        for p in &self.placements {
            if p.parent_internal != 0 {
                return true;
            }
            if wrap::implicit_placement(p.cmd.0.len() as u64, p.cmd.get(b'p') as u64) {
                if p.internal != next {
                    return true;
                }
                next += 1;
            }
        }
        next != self.next_placement
    }

    pub fn image(&self, id: u32) -> Option<&Image> {
        self.images.iter().find(|i| i.id == id)
    }
    fn lookup(&self, c: &Command) -> u32 {
        if c.get(b'I') != 0 {
            self.images
                .iter()
                .rev()
                .find(|i| i.number == c.get(b'I'))
                .map_or(0, |i| i.id)
        } else {
            c.get(b'i')
        }
    }

    fn discard_image(&mut self, id: u32) {
        if self.image(id).is_some() {
            self.placements.retain(|p| p.image != id);
            self.remove_orphans(true);
            self.images.retain(|img| img.id != id);
        }
    }

    fn insert(
        &mut self,
        mut id: u32,
        number: u32,
        bitmap: Bitmap,
        root_gap: u32,
        limit: usize,
    ) -> u32 {
        if id == 0 {
            id = 1;
            while self.image(id).is_some() {
                id += 1;
            }
        }
        let mut total = self.images.iter().map(|img| img.cost()).sum::<usize>() + bitmap.rgba.len();
        while wrap::image_eviction(total as u64, limit as u64, self.images.len() as u64) {
            let index = self
                .images
                .iter()
                .position(|i| !self.placements.iter().any(|p| p.image == i.id))
                .unwrap_or(0);
            let old = self.images.remove(index);
            self.placements.retain(|p| p.image != old.id);
            total -= old.cost();
        }
        if self.placements.iter().any(|p| p.cmd.get(b'P') != 0) {
            self.remove_orphans(false);
        }
        self.images.push(Image {
            id,
            number,
            frames: vec![(bitmap, root_gap)],
            current: 0,
            elapsed: 0,
            state: 1,
            loops: 0,
            completed: 0,
        });
        id
    }

    // Resolve an omitted Q once, before the child is installed. Named placements
    // take priority, with the lowest ID winning. Zero denotes an anonymous parent.
    fn bind_parent(&self, id: u32, c: &mut Command) -> Result<u32> {
        let parent = c.get(b'P');
        if self.image(parent).is_none() {
            return Err("ENOPARENT: parent image not found");
        }
        let requested = c.get(b'Q');
        let mut ancestor = self
            .placements
            .iter()
            .filter(|p| p.image == parent && (requested == 0 || p.cmd.get(b'p') == requested))
            .min_by_key(|p| p.key())
            .ok_or("ENOPARENT: parent placement not found")?;
        let internal = ancestor.internal;
        c.set(b'Q', ancestor.cmd.get(b'p') as i64);
        let pid = c.get(b'p');
        for depth in 1..=8 {
            if wrap::parent_cycle(id, ancestor.image, pid, ancestor.cmd.get(b'p')) {
                return Err(if depth == 1 {
                    "EINVAL: placement cannot be its own parent"
                } else {
                    "ECYCLE: parent chain creates a cycle"
                });
            }
            let next = ancestor.parent();
            if next.0 == 0 {
                return Ok(internal);
            }
            ancestor = self
                .placements
                .iter()
                .find(|p| p.key() == next)
                .ok_or("ENOENT: parent chain ancestor not found")?;
        }
        Err("ETOODEEP: parent chain too deep")
    }

    fn remove_orphans(&mut self, release: bool) {
        while self.placements.iter().any(|p| p.cmd.get(b'P') != 0) {
            let keys: std::collections::BTreeSet<_> = self
                .placements
                .iter()
                .map(Placement::key)
                .collect();
            let mut removed = std::collections::BTreeSet::new();
            self.placements.retain(|p| {
                let parent = p.cmd.get(b'P');
                if parent == 0 || keys.contains(&p.parent()) {
                    return true;
                }
                removed.insert(p.image);
                false
            });
            if removed.is_empty() {
                break;
            }
            if release {
                self.images.retain(|i| {
                    !removed.contains(&i.id) || self.placements.iter().any(|p| p.image == i.id)
                });
            }
        }
    }

    fn place(&mut self, t: &mut Terminal, id: u32, mut c: Command) -> Result<()> {
        let image = self.image(id).ok_or(MISSING)?;
        // Clamp once at insertion. Later metric changes affect the size
        // calculation but cannot recover a discarded offset.
        if let Some((width, height, _)) = t.metrics {
            for (key, value) in &mut c.0 {
                let size = match *key {
                    b'X' => width,
                    b'Y' => height,
                    _ => continue,
                };
                if size != 0 {
                    *value = wrap::placement_offset(*value as u32, size.min(65535)) as i64;
                }
            }
        }
        let draw = super::layout(t, image.bitmap(), &c);
        let virtual_image = c.get(b'U') == 1;
        let relative = c.get(b'P') != 0;
        if relative && virtual_image {
            return Err("EINVAL: virtual placement cannot refer to a parent");
        }
        let parent_internal = if relative { self.bind_parent(id, &mut c)? } else { 0 };
        let pid = c.get(b'p');
        // Replacing an explicit ID must never remove a same-numbered
        // automatic placement. Rollover can reuse an automatic key.
        let internal = if pid == 0 { self.next_placement } else { 0 };
        self.placements.retain(|p| {
            p.image != id || p.internal != internal || p.cmd.get(b'p') != pid
        });
        if !wrap::bank_placements(self.placements.len() as u64 + 1) {
            return Err(LARGE);
        }
        let mut pin = 0;
        if !virtual_image && !relative {
            let (x, y) = (t.cursor.x as usize, t.cursor.y as usize);
            let a = &mut t.grid[y].cells[x].annotation;
            if a.pin == 0 {
                self.pin = wrap::next_nonzero(self.pin);
                a.pin = self.pin;
            }
            pin = a.pin;
            if c.get(b'C') == 0 {
                assert!(t.cursor.x < t.cols);
                let (dest, wraps) = wrap::image_destination(t.cursor.x, draw.columns, t.cols);
                for _ in 0..wrap::image_lines(draw.rows, wraps as u32, t.rows as u32 * 2) {
                    t.line_feed();
                }
                t.cursor.x = dest;
                t.cursor.pending = false;
            }
        }
        let internal = self.allocate_placement(&c);
        self.placements.push(Placement {
            internal,
            parent_internal,
            image: id,
            pin,
            cmd: c,
        });
        Ok(())
    }

    fn delete(&mut self, t: &Terminal, c: &Command) {
        let key = c.byte(b'd', b'a');
        let id = self.lookup(c);
        let pid = c.get(b'p');
        let mode = key.to_ascii_lowercase();
        let mut ids = Vec::new();
        let mut remove = Vec::new();
        for (index, draw) in self.draws(t).iter().enumerate() {
            let hit = match mode {
                b'a' => draw.visible && self.placements[index].pin != 0,
                _ if wrap::delete_named(mode as u16) => {
                    draw.image == id && wrap::placement_matches(pid, self.placements[index].cmd.get(b'p'))
                }
                b'r' => wrap::image_range(draw.image, c.get(b'x'), c.get(b'y')),
                b'z' => !draw.virtual_image && draw.z == c.get(b'z') as i32,
                b'c' => draw.contains(t.cursor.x as i32, t.cursor.y as i32),
                _ if wrap::delete_position(mode as u16) => {
                    let x = if mode == b'y' {
                        draw.col
                    } else {
                        (c.get(b'x') as i32).saturating_sub(1)
                    };
                    let y = if mode == b'x' {
                        draw.row
                    } else {
                        (c.get(b'y') as i32).saturating_sub(1)
                    };
                    draw.contains(x, y)
                        && wrap::delete_layer(mode as u32, draw.z as u32, c.get(b'z'))
                }
                _ => false,
            };
            if hit {
                remove.push(index);
                ids.push(draw.image);
            }
        }
        for i in remove.into_iter().rev() {
            self.placements.remove(i);
        }
        if key.is_ascii_uppercase() {
            self.images.retain(|img| {
                let targeted = match mode {
                    _ if wrap::delete_named(mode as u16) => id == img.id && (pid == 0 || ids.contains(&img.id)),
                    b'r' => wrap::image_range(img.id, c.get(b'x'), c.get(b'y')),
                    _ => ids.contains(&img.id),
                };
                !targeted || self.placements.iter().any(|p| p.image == img.id)
            });
        }
        self.remove_orphans(key.is_ascii_uppercase());
    }

    fn execute(
        &mut self,
        t: &mut Terminal,
        c: &mut Command,
        bytes: &[u8],
        limit: usize,
    ) -> Result<bool> {
        let action = c.byte(b'a', b't');
        if action == b'd' {
            self.pending = None;
        }
        if !wrap::image_ids(c.get(b'i'), c.get(b'I')) {
            return Err("EINVAL: image ID and number are mutually exclusive");
        }
        if wrap::animation_action(action as u32, c.get(b'd')) {
            let id = self.lookup(c);
            let available = wrap::image_budget(
                limit as u64,
                self.images.iter().map(Image::cost).sum::<usize>() as u64,
            ) as usize;
            // A frame number is returned only once a destination was resolved.
            let edit = c.get(b'r');
            if action == b'f' {
                c.set(b'r', 0);
            }
            let Some(img) = self.images.iter_mut().find(|i| i.id == id) else {
                return Err(MISSING);
            };
            c.set(b'i', id as i64);
            match action {
                b'a' => {
                    img.control(c);
                    return Ok(false);
                }
                b'f' => {
                    let frame = c.bitmap(bytes, limit)?;
                    if wrap::frame_dimensions(
                        frame.width, frame.height, img.bitmap().width, img.bitmap().height,
                    ) {
                        c.set(b'r', edit as i64);
                    }
                    img.frame(c, frame, available)?;
                }
                b'c' => img.compose(c)?,
                _ => {
                    if wrap::delete_last_frame(img.frames.len() as u64, c.get(b'd') as u64) {
                        self.placements.retain(|p| p.image != id);
                        self.images.retain(|i| i.id != id);
                        self.remove_orphans(true);
                    } else {
                        img.delete_frame(c.get(b'r') as usize);
                    }
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        if action == b'd' {
            self.delete(t, c);
            return Ok(false);
        }
        if action == b'p' {
            let id = self.lookup(c);
            c.set(b'i', id as i64);
            self.place(t, id, c.clone())?;
            return Ok(true);
        }
        if !wrap::bitmap_action(action as u16) {
            return Ok(false);
        }
        let img = c.bitmap(bytes, limit)?;
        if action == b'q' {
            return Ok(true);
        }
        let mut id = c.get(b'i');
        if !wrap::named_image(id, c.get(b'I')) {
            // Anonymous Kitty images use the high ID range. Numbered images
            // and Sixel images take the lowest free positive ID instead.
            id = wrap::automatic_start(self.next);
            while self.image(id).is_some() {
                id = wrap::next_nonzero(id);
            }
            self.next = id.wrapping_add(1);
        }
        let id = self.insert(id, c.get(b'I'), img, 0, limit);
        if c.get(b'I') != 0 {
            c.set(b'i', id as i64);
        }
        if action == b'T' {
            self.place(t, id, c.clone())?;
        }
        Ok(true)
    }

    fn kitty(
        &mut self,
        t: &mut Terminal,
        body: &[u8],
        limit: usize,
        sources: &[Source<'_>],
    ) -> Option<Event> {
        let body = body.strip_prefix(b"G")?;
        let mut fields = body.splitn(2, |&b| b == b';');
        let Some(mut c) = Command::parse(fields.next()?) else {
            self.pending = None;
            return None;
        };
        let mut bytes = Vec::new();
        let more = c.get(b'm') == 1;
        let kind = wrap::transfer_kind(c.byte(b'a', b't') as u16);
        let transfer = kind != 0;
        if self.pending.is_none() && wrap::replace_by_id(kind as u32, c.get(b'I')) {
            self.discard_image(c.get(b'i'));
        }
        let medium = c.byte(b't', b'd');
        if wrap::external_medium(kind as u32, c.get(b'a'), medium as u32) {
            self.pending = None;
            let name =
                clipboard::decode(std::str::from_utf8(fields.next().unwrap_or_default()).ok()?)?;
            let kind = match medium {
                b'f' => Medium::File,
                b't' => Medium::TemporaryFile,
                b's' => Medium::SharedMemory,
                _ => return c.reply(MEDIUM),
            };
            let Some(source) = sources.iter().find(|s| s.medium == kind && s.name == name) else {
                return c.reply(MEDIUM);
            };
            let offset = c.get(b'O') as usize;
            let count = c.get(b'S') as usize;
            if !wrap::transfer_slice(offset as u64, count as u64, source.bytes.len() as u64) {
                return c.reply(INVALID);
            }
            let end = if count == 0 { source.bytes.len() } else { offset + count };
            let data = &source.bytes[offset..end];
            if data.len() > MAX_BYTES {
                return c.reply(LARGE);
            }
            return self.run(t, c, data, limit);
        }
        if transfer {
            if let Some((mut initial, previous)) = self.pending.take() {
                if c.get(b'q') != 0 {
                    initial.set(b'q', c.get(b'q') as i64);
                }
                c = initial;
                bytes = previous;
            }
        }
        let decoded =
            clipboard::decode(std::str::from_utf8(fields.next().unwrap_or_default()).ok()?)?;
        if !wrap::transfer_budget(bytes.len() as u64, decoded.len() as u64) {
            return c.reply(LARGE);
        }
        bytes.extend_from_slice(&decoded);
        if transfer && more {
            self.pending = Some((c, bytes));
            return None;
        }
        self.run(t, c, &bytes, limit)
    }

    fn run(
        &mut self,
        t: &mut Terminal,
        mut c: Command,
        bytes: &[u8],
        limit: usize,
    ) -> Option<Event> {
        match self.execute(t, &mut c, bytes, limit) {
            Ok(false) => None,
            Ok(true) => c.reply("OK"),
            Err(message) => c.reply(message),
        }
    }
}

impl Bank {
    // A pin can be shared by multiple placements at the same position.
    fn reconcile<'a>(&mut self, rows: impl Iterator<Item = &'a mut crate::Row>) {
        let mut wanted = std::collections::BTreeMap::new();
        for p in &self.placements {
            wanted.insert(p.pin, false);
        }
        for row in rows {
            if let Some(cells) = row.cells.storage.expanded.get_mut() {
                for cell in cells {
                    let pin = &mut cell.annotation.pin;
                    if *pin != 0 {
                        if let Some(found) = wanted.get_mut(pin) {
                            *found = true;
                        } else {
                            *pin = 0;
                        }
                    }
                }
            }
        }
        self.placements.retain(|p| p.pin == 0 || wanted[&p.pin]);
        self.remove_orphans(false);
    }
}

impl Terminal {
    pub(crate) fn prune_images(&mut self, clear: bool) {
        let alt = self.is_alternate() as usize;
        if let Some(engine) = &mut self.rasters {
            let bank = &mut engine.data.banks[alt];
            if clear {
                bank.clear_screen();
            }
            bank.reconcile(self.history.iter_mut().chain(&mut self.grid.rows));
        }
    }

    /// Enable built-in packet execution. Zero disables graphics. Reconfiguration clears resources.
    pub fn set_image_limit(&mut self, limit: usize) {
        if self.rasters.is_some() {
            self.prune_images(true);
            for s in self
                .primary
                .iter_mut()
                .chain(self.inactive_alt.as_deref_mut())
            {
                Bank::default().reconcile(s.history.iter_mut().chain(&mut s.grid.rows));
            }
            // Preserve the overflow sentinel when changing packet limits mid-command.
            self.parser.payload.truncate(4097);
        }
        self.graphics_host = limit != 0;
        self.rasters = (limit != 0).then(|| Engine::new(limit));
        self.dirty.reset(self.rows);
    }

    pub(super) fn bank(&self) -> Option<&Bank> {
        Some(&self.rasters.as_ref()?.data.banks[self.is_alternate() as usize])
    }

    pub fn image(&self, id: u32) -> Option<&Bitmap> {
        Some(self.bank()?.image(id)?.bitmap())
    }

    pub(crate) fn raster_packet(&mut self, packet: Graphics, sources: &[Source<'_>]) {
        let Some(mut engine) = self.rasters.take() else {
            self.events.push(Event::Graphics(packet));
            return;
        };
        let limit = engine.data.limit;
        let bank = &mut engine.data.banks[self.is_alternate() as usize];
        let previous = bank.placements.len();
        match packet {
            Graphics::Overflow => bank.pending = None,
            Graphics::Kitty(data) => {
                if let Some(event) = bank.kitty(self, &data, limit, sources) {
                    self.events.push(event);
                }
            }
            Graphics::Sixel(data) => {
                if let Some(bitmap) = engine.data.sixel.decode(&data, limit, false) {
                    // Preserve the stored Sixel interval in version 2 and 3 snapshots.
                    let id = bank.insert(0, 0, bitmap, 40, limit);
                    let _ = bank.place(self, id, Command::default());
                }
            }
        }
        if wrap::recheck_pins(
            previous as u64, bank.placements.len() as u64, bank.pending.is_some() as u64,
        ) {
            bank.reconcile(self.history.iter_mut().chain(&mut self.grid.rows));
        }
        self.dirty.reset(self.rows);
        self.rasters = Some(engine);
    }
}
