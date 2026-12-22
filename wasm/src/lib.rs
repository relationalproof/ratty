//! Decode one complete zlib stream within the terminal's output limit.
use miniz_oxide::inflate::{
    TINFLStatus,
    core::{DecompressorOxide, decompress as inflate, inflate_flags::*},
};

pub fn decompress(input: &[u8], out: &mut [u8]) -> Result<usize, ()> {
    let (status, used, written) = inflate(
        &mut DecompressorOxide::new(),
        input,
        out,
        0,
        TINFL_FLAG_PARSE_ZLIB_HEADER | TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
    );
    if status == TINFLStatus::Done && used == input.len() {
        Ok(written)
    } else {
        Err(())
    }
}
