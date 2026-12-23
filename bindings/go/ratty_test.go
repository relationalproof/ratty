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

func TestFullABI(t *testing.T) {
	s, err := New(8, 2, 2)
	if err != nil {
		t.Fatal(err)
	}
	defer s.Close()
	if rows, err := s.DirtyRows(); err != nil || len(rows) != 2 || rows[1] != 1 {
		t.Fatal(rows, err)
	}
	feed := func(data string) {
		if n, err := s.Feed([]byte(data)); n != len(data) || err != nil {
			t.Fatal(n, err)
		}
	}
	feed("A\r\n\x1b[31m界\r\nB")
	if state, err := s.State(); err != nil || state.History != 1 {
		t.Fatal(state, err)
	}
	if cell, err := s.Cell(0, -1); err != nil || cell.Text != "A" {
		t.Fatal(cell, err)
	}
	if cell, err := s.Cell(0, 0); err != nil || cell.Text != "界" || cell.Kind != 2 || cell.FG != 1 {
		t.Fatal(cell, err)
	}
	if _, err := s.Cell(8, 0); err == nil {
		t.Fatal("accepted invalid column")
	}
	if err := s.Resize(10, 4, 8, 16); err != nil {
		t.Fatal(err)
	}
	feed("\x1b[?1;1004;1000;1006;2004h")
	if b, err := s.Focus(true); err != nil || string(b) != "\x1b[I" {
		t.Fatal(b, err)
	}
	if flag, err := s.PasteCheck([]byte("\x1b[201~")); err != nil || !flag {
		t.Fatal(flag, err)
	}
	if b, err := s.Paste([]byte("a\nb")); err != nil || string(b) != "\x1b[200~a\nb\x1b[201~" {
		t.Fatal(b, err)
	}
	if b, err := s.Key(Key{Key: 78, Action: 1}); err != nil || string(b) != "\x1bOA" {
		t.Fatal(b, err)
	}
	if b, err := s.Mouse(0, 1, 0, true, 8, 16); err != nil || string(b) != "\x1b[<0;2;2M" {
		t.Fatal(b, err)
	}
	if err := s.ImageLimit(4096); err != nil {
		t.Fatal(err)
	}
	feed("\x1b[H\x1b_Ga=T,i=7,f=24,s=1,v=1,c=1,r=1,C=1;/wAA\x1b\\")
	if changed, err := s.Tick(1); err != nil || changed {
		t.Fatal(changed, err)
	}
	f, err := s.Repaint(80, 64, -1, 1)
	if err != nil || f.Stride != 320 || len(f.Damage) != 1 {
		t.Fatal(f.Stride, err)
	}
	if p, err := s.Paint(80, 64); err != nil || !bytes.Equal(f.Pixels, p) {
		t.Fatal(err)
	}
	if f, err := s.Repaint(80, 64, -1, 1); err != nil || len(f.Damage) != 0 {
		t.Fatal(err)
	}
	if err := s.DropSurface(); err != nil {
		t.Fatal(err)
	}
	if f.Pixels[0] != 255 {
		t.Fatal("lost copied pixels")
	}
}
