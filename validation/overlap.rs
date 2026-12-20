use super::triangle;
use eframe::egui::Color32;
use std::{hint::black_box, time::Instant};

#[test]
fn overlap_comparison() {
    const SIDE: usize = 96;
    let size = SIDE as f32;
    let cases = [
        ("flat-front", [0., 0., 8.], 2.),
        ("flat-back", [0., 0., 1.], 7.),
        ("horizontal", [0.12, 0., 0.], 4.),
        ("diagonal", [0.11, -0.08, 2.], 3.),
        ("near-edge", [-0.09, -0.03, 7.], 1.5),
    ];
    for (name, [sx, sy, offset], flat) in cases {
        for reverse in [false, true] {
            let polygon = |x, y| [[0., 0., offset], [size, 0., x], [0., size, y]];
            let tilted = polygon(offset + sx * size, offset + sy * size);
            let level = [[0., 0., flat], [size, 0., flat], [0., size, flat]];
            let mut faces = [(tilted, Color32::RED), (level, Color32::BLUE)];
            if reverse {
                faces.reverse();
            }
            let mut seen = None;
            for per_pixel in [false, true] {
                let mut out = vec![Color32::TRANSPARENT; SIDE * SIDE];
                let mut depth = vec![f32::NEG_INFINITY; SIDE * SIDE];
                let start = Instant::now();
                for _ in 0..20 {
                    out.fill(Color32::TRANSPARENT);
                    depth.fill(f32::NEG_INFINITY);
                    let mut order = faces;
                    if !per_pixel {
                        order.sort_by(|a, b| {
                            let mean = |f: [[f32; 3]; 3]| f.iter().map(|p| p[2]).sum::<f32>() / 3.;
                            mean(a.0).total_cmp(&mean(b.0))
                        });
                    }
                    for (index, (mut f, col)) in order.into_iter().enumerate() {
                        if !per_pixel {
                            for p in &mut f {
                                p[2] = index as f32
                            }
                        }
                        triangle(&mut out, &mut depth, SIDE, SIDE, f, col);
                    }
                    black_box(&out);
                }
                let micros = start.elapsed().as_micros();
                let mut errors = 0;
                let mut checked = 0;
                for y in 0..SIDE {
                    for x in 0..SIDE {
                        let xx = x as f64 + 0.5;
                        let yy = y as f64 + 0.5;
                        if xx + yy >= SIDE as f64 {
                            continue;
                        }
                        let expected_z =
                            f64::from(sx) * xx + f64::from(sy) * yy + f64::from(offset);
                        if (expected_z - f64::from(flat)).abs() < 0.0001 {
                            continue;
                        }
                        let expected = if expected_z > f64::from(flat) {
                            Color32::RED
                        } else {
                            Color32::BLUE
                        };
                        checked += 1;
                        if out[y * SIDE + x] != expected {
                            errors += 1;
                        }
                    }
                }
                println!("case={name} order={} method={} pixels={checked} wrong={errors} frames=20 total_us={micros}",if reverse{"BA"}else{"AB"},if per_pixel{"depth"}else{"sorted"});
                if per_pixel {
                    assert_eq!(errors, 0);
                    if name.starts_with("flat") {
                        assert_eq!(seen, Some(0));
                    } else {
                        assert!(seen.unwrap() > errors);
                    }
                } else {
                    seen = Some(errors);
                }
            }
        }
    }
}
