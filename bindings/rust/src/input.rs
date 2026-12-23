use super::{Bytes, Error, Handle, Terminal, check};

unsafe extern "C" {
    fn ratty_v1_focus(t: Handle, focused: u8, out: *mut Bytes) -> i32;
    fn ratty_v1_paste_check(t: Handle, p: *const u8, n: usize, flag: *mut u8) -> i32;
    fn ratty_v1_paste(t: Handle, p: *const u8, n: usize, out: *mut Bytes) -> i32;
    fn ratty_v1_key(
        t: Handle,
        key: u8,
        action: u8,
        mods: u8,
        consumed: u8,
        composing: u8,
        cp: u32,
        text: *const u8,
        n: usize,
        out: *mut Bytes,
    ) -> i32;
    fn ratty_v1_mouse(
        t: Handle,
        action: u8,
        button: u8,
        mods: u8,
        held: u8,
        x: i32,
        y: i32,
        out: *mut Bytes,
    ) -> i32;
}

#[derive(Default)]
pub struct Key<'a> {
    pub key: u8,
    pub action: u8,
    pub mods: u8,
    pub consumed: u8,
    pub composing: bool,
    pub unshifted: Option<char>,
    pub text: &'a str,
}

impl Terminal {
    pub fn focus(&mut self, focused: bool) -> Result<Vec<u8>, Error> {
        self.read(|t, out| unsafe { ratty_v1_focus(t, focused.into(), out) })
    }

    pub fn paste_check(&mut self, data: &[u8]) -> Result<bool, Error> {
        let mut flag = 0;
        check(unsafe {
            ratty_v1_paste_check(self.0.as_ptr(), data.as_ptr(), data.len(), &mut flag)
        })?;
        Ok(flag != 0)
    }

    pub fn paste(&mut self, data: &[u8]) -> Result<Vec<u8>, Error> {
        self.read(|t, out| unsafe { ratty_v1_paste(t, data.as_ptr(), data.len(), out) })
    }

    pub fn key(&mut self, k: Key<'_>) -> Result<Vec<u8>, Error> {
        self.read(|t, out| unsafe {
            ratty_v1_key(
                t,
                k.key,
                k.action,
                k.mods,
                k.consumed,
                k.composing.into(),
                k.unshifted.map_or(0, u32::from),
                k.text.as_ptr(),
                k.text.len(),
                out,
            )
        })
    }

    pub fn mouse(
        &mut self,
        action: u8,
        button: u8,
        mods: u8,
        held: bool,
        x: i32,
        y: i32,
    ) -> Result<Vec<u8>, Error> {
        self.read(|t, out| unsafe {
            ratty_v1_mouse(t, action, button, mods, held.into(), x, y, out)
        })
    }
}
