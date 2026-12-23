package ratty

/*
#include <ratty.h>
*/
import "C"

func flag(v bool) C.uint8_t {
	if v {
		return 1
	}
	return 0
}

type Key struct {
	Key, Action, Mods, Consumed uint8
	Composing                   bool
	Unshifted                   rune
	Text                        string
}

func (t *Terminal) Key(k Key) ([]byte, error) {
	data := []byte(k.Text)
	return t.read(func(h *C.Ratty, out *C.RattyBytes) C.int32_t {
		return C.ratty_v1_key(h, C.uint8_t(k.Key), C.uint8_t(k.Action), C.uint8_t(k.Mods),
			C.uint8_t(k.Consumed), flag(k.Composing), C.uint32_t(k.Unshifted), ptr(data), C.size_t(len(data)), out)
	})
}

func (t *Terminal) Mouse(action, button, mods uint8, held bool, x, y int32) ([]byte, error) {
	return t.read(func(h *C.Ratty, out *C.RattyBytes) C.int32_t {
		return C.ratty_v1_mouse(h, C.uint8_t(action), C.uint8_t(button), C.uint8_t(mods), flag(held), C.int32_t(x), C.int32_t(y), out)
	})
}

func (t *Terminal) Focus(focused bool) ([]byte, error) {
	return t.read(func(h *C.Ratty, out *C.RattyBytes) C.int32_t { return C.ratty_v1_focus(h, flag(focused), out) })
}

func (t *Terminal) PasteCheck(data []byte) (bool, error) {
	var confirm C.uint8_t
	err := t.withHandle(func(h *C.Ratty) C.int32_t {
		return C.ratty_v1_paste_check(h, ptr(data), C.size_t(len(data)), &confirm)
	})
	return confirm != 0, err
}

func (t *Terminal) Paste(data []byte) ([]byte, error) {
	return t.read(func(h *C.Ratty, out *C.RattyBytes) C.int32_t {
		return C.ratty_v1_paste(h, ptr(data), C.size_t(len(data)), out)
	})
}
