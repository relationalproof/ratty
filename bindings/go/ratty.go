// Package ratty owns terminal sessions backed by Ratty ABI 1.
package ratty

/*
#cgo LDFLAGS: -lratty
#include <ratty.h>
*/
import "C"
import (
	"errors"
	"fmt"
	"sync"
	"unsafe"
)

// Copies share one lifetime. Call Close when the last user is done.
type Terminal struct{ state *session }
type session struct {
	mu     sync.Mutex
	handle *C.Ratty
}

var ErrClosed = errors.New("terminal closed")

func check(code C.int32_t) error {
	if code != C.RATTY_OK {
		return fmt.Errorf("Ratty status %d", code)
	}
	return nil
}

func ABIVersion() uint32    { return uint32(C.ratty_abi_version()) }
func ReaderVersion() uint16 { return uint16(C.ratty_v1_reader_version()) }

func create(init func(**C.Ratty) C.int32_t) (*Terminal, error) {
	if C.ratty_abi_version() != C.RATTY_ABI_VERSION {
		return nil, errors.New("unsupported Ratty ABI")
	}
	var h *C.Ratty
	if err := check(init(&h)); err != nil {
		return nil, err
	}
	return &Terminal{&session{handle: h}}, nil
}

func New(cols, rows uint16, history uint) (*Terminal, error) {
	return create(func(out **C.Ratty) C.int32_t {
		return C.ratty_v1_new(C.uint16_t(cols), C.uint16_t(rows), C.size_t(history), out)
	})
}

func ptr(data []byte) *C.uint8_t { return (*C.uint8_t)(unsafe.Pointer(unsafe.SliceData(data))) }

func Restore(data []byte) (*Terminal, error) {
	return create(func(out **C.Ratty) C.int32_t {
		return C.ratty_v1_restore(ptr(data), C.size_t(len(data)), out)
	})
}

func (t *Terminal) withHandle(call func(*C.Ratty) C.int32_t) error {
	if t == nil || t.state == nil {
		return ErrClosed
	}
	t.state.mu.Lock()
	defer t.state.mu.Unlock()
	if t.state.handle == nil {
		return ErrClosed
	}
	return check(call(t.state.handle))
}

func (t *Terminal) Close() {
	_ = t.withHandle(func(h *C.Ratty) C.int32_t {
		C.ratty_v1_free(h)
		t.state.handle = nil
		return C.RATTY_OK
	})
}

// Feed returns the consumed byte count. Drain events before retrying the suffix.
func (t *Terminal) Feed(data []byte) (int, error) {
	var n C.size_t
	err := t.withHandle(func(h *C.Ratty) C.int32_t {
		return C.ratty_v1_feed(h, ptr(data), C.size_t(len(data)), &n)
	})
	return int(n), err
}

func (t *Terminal) Resize(cols, rows uint16, w, h uint32) error {
	return t.withHandle(func(handle *C.Ratty) C.int32_t {
		return C.ratty_v1_resize(handle, C.uint16_t(cols), C.uint16_t(rows), C.uint32_t(w), C.uint32_t(h))
	})
}

func (t *Terminal) read(call func(*C.Ratty, *C.RattyBytes) C.int32_t) ([]byte, error) {
	var data []byte
	err := t.withHandle(func(h *C.Ratty) C.int32_t {
		var out C.RattyBytes
		status := call(h, &out)
		if status == C.RATTY_OK && out.len > 0 {
			// Copy before unlocking. A subsequent call can invalidate the slice.
			data = copyBytes(out)
		}
		return status
	})
	return data, err
}

func (t *Terminal) Text() (string, error) {
	data, err := t.read(func(h *C.Ratty, out *C.RattyBytes) C.int32_t { return C.ratty_v1_text(h, out) })
	return string(data), err
}

func (t *Terminal) Events() ([]byte, error) {
	return t.read(func(h *C.Ratty, out *C.RattyBytes) C.int32_t { return C.ratty_v1_events(h, out) })
}

func (t *Terminal) Snapshot(limit uint) ([]byte, error) {
	return t.SnapshotFor(ReaderVersion(), limit)
}

func (t *Terminal) SnapshotFor(reader uint16, limit uint) ([]byte, error) {
	return t.read(func(h *C.Ratty, out *C.RattyBytes) C.int32_t {
		return C.ratty_v1_snapshot(h, C.uint16_t(reader), C.size_t(limit), out)
	})
}
