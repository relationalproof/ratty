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

#[test]
fn repeated_samples_preserve_distinct_backgrounds_and_clipped_edges() {
    let bitmap = Bitmap {
        width: 2,
        height: 3,
        rgba: Arc::new(vec![
            1, 2, 3, 4, 5, 6, 7, 8,
            255, 0, 0, 127, 0, 255, 0, 0,
            0, 0, 255, 128, 100, 90, 80, 255,
        ]),
    };
    for height in [2, 3, 7, 14, u32::MAX] {
        let draw = Draw {
            width: 7,
            height,
            row: -1,
            source_y: 1,
            source_width: 2,
            source_height: 2,
            ..Draw::default()
        };
        let p = Projection::new(draw, (1, 1), 8, 12).unwrap();
        let bottom = p.bounds.bottom();
        for top in 0..bottom {
            let area = Rect { x: 1, y: top, width: 5, height: bottom - top };
            let mut actual = [0; 8 * 12 * 4];
            for y in 0..12 {
                // Only the last pixel in the clipped span differs on
                // some rows. Its source can be completely transparent.
                actual[(y * 8 + 5) * 4] = (y / 3) as u8;
                actual[(y * 8 + 2) * 4 + 3] = (y / 4 * 80) as u8;
                actual[(y * 8 + 7) * 4] = y as u8;
            }
            let mut expected = actual;
            for y in top..bottom {
                let sy = 1 + (y + 1) * 2 / height;
                for x in 1..6 {
                    let src = ((sy * 2 + x * 2 / 7) * 4) as usize;
                    let dst = ((y * 8 + x) * 4) as usize;
                    blend(&mut expected[dst..dst + 4], &bitmap.rgba[src..src + 4]);
                }
            }
            p.paint(&bitmap, area, 8, &mut actual);
            assert_eq!(actual, expected);
        }
    }
}
