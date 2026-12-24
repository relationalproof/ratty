use super::*;

#[test]
fn clipped_sampling_matches_direct_division() {
    let bitmap = Bitmap {
        width: 68,
        height: 1,
        rgba: Arc::new((0..68).flat_map(|x| [x, 0, 0, 255]).collect()),
    };
    for source_width in 1..=65 {
        for width in (1..=65).chain([u32::MAX]) {
            // Start inside the source bitmap, clip the left edge at the
            // viewport, then repaint only the damaged suffix of the row.
            let draw = Draw {
                col: -((width / 3) as i32),
                width,
                height: 1,
                source_x: 3,
                source_width,
                source_height: 1,
                ..Draw::default()
            };
            let projection = Projection::new(draw, (1, 1), 67, 1).unwrap();
            let right = projection.bounds.right();
            let x = right / 4;
            let mut out = [0; 67 * 4];
            projection.paint(&bitmap, Rect { x, y: 0, width: right - x, height: 1 }, 67, &mut out);
            for (i, pixel) in out.chunks_exact(4).enumerate() {
                if (x..right).contains(&(i as u32)) {
                    let pos = (i as u64 + (width / 3) as u64) * source_width as u64;
                    assert_eq!(pixel, &[3 + (pos / width as u64) as u8, 0, 0, 255]);
                } else {
                    assert_eq!(pixel, &[0; 4]);
                }
            }
        }
    }
}
