package ratty

import (
	"bytes"
	"testing"
)

func TestResume(t *testing.T) {
	if _, err := New(0, 1, 0); err == nil {
		t.Fatal("accepted empty grid")
	}
	if _, err := Restore(nil); err == nil {
		t.Fatal("accepted empty snapshot")
	}
	a, err := New(8, 2, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer a.Close()
	if n, err := a.Feed([]byte("ab\x1b[6n\xe7")); n != 7 || err != nil {
		t.Fatal(n, err)
	}
	if _, err := a.Snapshot(1); err == nil {
		t.Fatal("ignored limit")
	}
	data, err := a.Snapshot(65536)
	if err != nil {
		t.Fatal(err)
	}
	alias := *a
	a.Close()
	if _, err := alias.Events(); err != ErrClosed {
		t.Fatal(err)
	}
	b, err := Restore(data)
	if err != nil {
		t.Fatal(err)
	}
	defer b.Close()
	if _, err := b.Feed([]byte("\x95\x8c")); err != nil {
		t.Fatal(err)
	}
	if text, err := b.Text(); text != "ab界\n" || err != nil {
		t.Fatal(text, err)
	}
	if data, err := b.Events(); string(data) != "\x06\x06\x00\x00\x00\x1b[1;3R" || err != nil {
		t.Fatal(data, err)
	}
	if err := b.Resize(12, 3, 8, 16); err != nil {
		t.Fatal(err)
	}
	if text, err := b.Text(); text != "ab界\n\n" || err != nil {
		t.Fatal(text, err)
	}
	if n, err := b.Feed(bytes.Repeat([]byte{7}, 300)); n != 256 || err != nil {
		t.Fatal(n, err)
	}
	if data, err := b.Events(); len(data) != 256 || err != nil {
		t.Fatal(len(data), err)
	}
}
