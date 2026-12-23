package ratty

/*
#include <ratty.h>
*/
import "C"
import (
	"encoding/binary"
	"unsafe"
)

type State struct {
	Cols, Rows, X, Y, SnapshotVersion                      uint16
	Visible, PendingWrap, Alternate                        bool
	KeyboardFlags                                          uint8
	History                                                uint32
	Images, Placements, Frames, DecodedBytes, PendingBytes uint
}

type Cell struct {
	Text                   string
	FG, BG, UnderlineColor uint32
	Flags                  uint16
	Kind, Underline        uint8
	Wrapped                bool
}

type Rect struct{ X, Y, Width, Height uint32 }
type Frame struct {
	Pixels []byte
	Damage []Rect
	Stride uint32
}

// Call only while the session lock protects the borrowed ABI bytes.
func copyBytes(src C.RattyBytes) []byte {
	if src.len == 0 {
		return nil
	}
	data := unsafe.Slice((*byte)(unsafe.Pointer(src.data)), int(src.len))
	return append([]byte(nil), data...)
}

func (t *Terminal) State() (State, error) {
	var s C.RattyState
	err := t.withHandle(func(h *C.Ratty) C.int32_t { return C.ratty_v1_state(h, &s) })
	return State{uint16(s.cols), uint16(s.rows), uint16(s.x), uint16(s.y), uint16(s.snapshot_version),
		s.visible != 0, s.pending_wrap != 0, s.alternate != 0, uint8(s.keyboard_flags), uint32(s.history),
		uint(s.images), uint(s.placements), uint(s.frames), uint(s.decoded_bytes), uint(s.pending_bytes)}, err
}

func (t *Terminal) Cell(x uint16, y int32) (Cell, error) {
	var cell Cell
	err := t.withHandle(func(h *C.Ratty) C.int32_t {
		var c C.RattyCell
		status := C.ratty_v1_cell(h, C.uint16_t(x), C.int32_t(y), &c)
		if status == 0 {
			cell = Cell{string(copyBytes(c.text)), uint32(c.fg), uint32(c.bg), uint32(c.underline_color),
				uint16(c.flags), uint8(c.kind), uint8(c.underline), c.wrapped != 0}
		}
		return status
	})
	return cell, err
}

func (t *Terminal) DirtyRows() ([]uint16, error) {
	data, err := t.read(func(h *C.Ratty, out *C.RattyBytes) C.int32_t { return C.ratty_v1_dirty_rows(h, out) })
	rows := make([]uint16, len(data)/2)
	for i := range rows {
		rows[i] = binary.LittleEndian.Uint16(data[i*2:])
	}
	return rows, err
}

func (t *Terminal) ImageLimit(limit uint) error {
	return t.withHandle(func(h *C.Ratty) C.int32_t { return C.ratty_v1_image_limit(h, C.size_t(limit)) })
}

func (t *Terminal) Tick(ms uint32) (bool, error) {
	var changed C.uint8_t
	err := t.withHandle(func(h *C.Ratty) C.int32_t { return C.ratty_v1_tick(h, C.uint32_t(ms), &changed) })
	return changed != 0, err
}

func (t *Terminal) Paint(w, h uint32) ([]byte, error) {
	return t.read(func(handle *C.Ratty, out *C.RattyBytes) C.int32_t {
		return C.ratty_v1_paint(handle, C.uint32_t(w), C.uint32_t(h), out)
	})
}

func (t *Terminal) Repaint(w, h uint32, low, high int32) (Frame, error) {
	var frame Frame
	err := t.withHandle(func(handle *C.Ratty) C.int32_t {
		var f C.RattyFrame
		status := C.ratty_v1_repaint(handle, C.uint32_t(w), C.uint32_t(h), C.int32_t(low), C.int32_t(high), &f)
		if status == 0 {
			frame.Pixels = copyBytes(f.pixels)
			frame.Stride = uint32(f.stride)
			if f.count > 0 {
				for _, r := range unsafe.Slice(f.damage, int(f.count)) {
					frame.Damage = append(frame.Damage, Rect{uint32(r.x), uint32(r.y), uint32(r.width), uint32(r.height)})
				}
			}
		}
		return status
	})
	return frame, err
}

func (t *Terminal) DropSurface() error {
	return t.withHandle(func(h *C.Ratty) C.int32_t { return C.ratty_v1_drop_surface(h) })
}
