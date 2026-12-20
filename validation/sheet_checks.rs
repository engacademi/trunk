//! Independent cells, axes, series and resource limits for the native CSV viewer.
use super::*;
use std::{fmt::Write, hint::black_box, time::Instant};

fn sheet(text: &str) -> Sheet {
    Sheet::new(parse(text.as_bytes()).unwrap())
}

#[test]
fn columns_and_rows_preserve_spreadsheet_values() {
    let input = "\u{feff}case,result V,notes\r\n\"warm, run\",1.25,\"first\r\nsecond\"\r\n\"cold \"\"A\"\"\",,ok\r\nrecord,7\r\n";
    let s = sheet(input);
    assert!(s.header);
    assert!(!s.simple());
    assert_eq!(s.table.total_cols, 3);
    assert_eq!(s.footer(), "3 rows  ·  3 columns");
    for (row, expected) in s.table.rows.iter().zip([
        vec!["case", "result V", "notes"],
        vec!["warm, run", "1.25", "first\r\nsecond"],
        vec!["cold \"A\"", "", "ok"],
        vec!["record", "7"],
    ]) {
        assert_eq!(row.iter().collect::<Vec<_>>(), expected);
    }
    assert_eq!(s.plot.points(0), &[Some([1., 1.25]), None, Some([3., 7.])]);
    assert_eq!(
        [0, 25, 26, 51, 52, 127].map(column_name),
        ["A", "Z", "AA", "AZ", "BA", "DX"]
    );
    assert!(parse(&[0xff, b',', b'x']).is_err());
}

#[test]
fn revision_axes_series_defaults_and_gaps_are_independent() {
    let a = "time (s),out (V)\r\n0,0\r\n1,0.632\r\n";
    let b = "0,0\n2,40\n1,20";
    for text in [a, b] {
        let workbook = Workbook::new([
            Preview::Absent,
            Preview::Sheet(parse(text.as_bytes()).unwrap()),
        ]);
        assert!(workbook.graph);
        assert!(matches!(workbook.sides[0], Side::Absent));
    }
    let control = sheet(a);
    assert_eq!(control.plot.points(0), &[Some([0., 0.]), Some([1., 0.632])]);
    assert_eq!(control.label(1), "out (V)");
    let headerless = sheet(b);
    assert!(!headerless.header);
    assert_eq!(
        headerless.plot.points(0),
        &[Some([0., 0.]), Some([2., 40.]), Some([1., 20.])]
    );
    let mixed = Workbook::new([
        Preview::Sheet(parse(a.as_bytes()).unwrap()),
        Preview::Sheet(parse(b"time,out,aux\n4,9,0").unwrap()),
    ]);
    assert!(!mixed.graph);
    assert!(!sheet("a,b\n1,2").simple());
    assert!(sheet("A,B").data().is_empty());
    assert!(sheet("").data().is_empty());
    let mut changed = sheet("aux,time (s),out (V)\n9,20,-2\n8,x,4\n7,3,NaN\n6,0,8\n5,,");
    assert_eq!(matched_columns(&control, &changed), vec![Some(1), Some(2)]);
    assert_eq!(
        matched_columns(&changed, &control),
        vec![None, Some(0), Some(1)]
    );
    assert_eq!(
        matched_columns(&sheet("t,V,V\n0,1,2"), &sheet("V,t,V\n2,0,1")),
        vec![Some(1), Some(0), Some(2)]
    );
    assert!(!control.plot.compatible(&changed.plot));
    changed.x = Some(1);
    changed.y = vec![2];
    changed.replot();
    assert!(control.plot.compatible(&changed.plot));
    assert_eq!(
        changed.plot.points(0),
        &[Some([20., -2.]), None, None, Some([0., 8.]), None]
    );
    changed.x = None;
    changed.y.push(0);
    changed.replot();
    assert_eq!(
        changed.plot.points(1),
        &[
            Some([1., 9.]),
            Some([2., 8.]),
            Some([3., 7.]),
            Some([4., 6.]),
            Some([5., 5.])
        ]
    );
    let single = sheet("result,note\n1,pass\n2,done");
    assert_eq!(single.plot.points(0), &[Some([1., 1.]), Some([2., 2.])]);
}

#[test]
fn larger_files_report_total_and_retained_dimensions() {
    let s = sheet(&format!("a,b\n{}", "1,2\n".repeat(MAX_ROWS + 5)));
    assert_eq!(s.table.total_rows, MAX_ROWS + 6);
    assert_eq!(s.table.rows.len(), MAX_ROWS);
    assert!(s.footer().contains("16384 of 16390 rows"));
    assert!(!cell_changed(&s, 16385, Some(0), Some("2")));
    assert!(cell_changed(&s, 16391, Some(0), Some("2")));
    assert!(s.simple());
    assert!(!sheet(&format!("a,b\n{}2,missing\n", "1,2\n".repeat(MAX_ROWS))).simple());
    assert_eq!(s.plot.points(0).len(), PLOT_ROWS);
    let wide = std::iter::repeat_n("1", MAX_COLS + 3)
        .collect::<Vec<_>>()
        .join(",");
    let s = sheet(&format!("{wide}\n").repeat(MAX_CELLS / MAX_COLS + 1));
    assert_eq!(s.table.total_cols, 131);
    assert_eq!(s.table.width, 128);
    assert!(!cell_changed(&s, 0, None, Some("new header")));
    assert_eq!(s.table.rows.len(), MAX_CELLS / MAX_COLS);
}

#[test]
fn csv_qualification() {
    // Frozen a7fc414 reader is exercised against exactly the same data and expected outcomes.
    type Case<'a> = (&'a str, usize, &'a [Option<[f64; 2]>]);
    let cases: [Case; 8] = [
        (
            "time (s),out (V)\r\n0,0\r\n1,0.632",
            2,
            &[Some([0., 0.]), Some([1., 0.632])],
        ),
        ("x,y\n0,1\n1,2", 2, &[Some([0., 1.]), Some([1., 2.])]),
        (
            "0,1\n1,3\n2,6",
            3,
            &[Some([0., 1.]), Some([1., 3.]), Some([2., 6.])],
        ),
        ("x,y\n1,3\n0,2", 2, &[Some([1., 3.]), Some([0., 2.])]),
        ("x,y,z\n0,1,2\n1,2,3", 2, &[Some([0., 1.]), Some([1., 2.])]),
        (
            "case,V\n\"new,\nrev\",2\nold,3",
            2,
            &[Some([1., 2.]), Some([2., 3.])],
        ),
        ("x,y\n0,NaN\n1,1", 2, &[None, Some([1., 1.])]),
        (
            "s,y\n2,12\n3,\n4,7",
            3,
            &[Some([2., 12.]), None, Some([4., 7.])],
        ),
    ];
    let mut old_correct = 0;
    for (text, rows, points) in cases {
        if let Some(trace) = legacy::csv_trace(text) {
            let old: Vec<_> = trace.points.into_iter().map(Some).collect();
            if old.len() == rows && old == points {
                old_correct += 1;
            }
        }
        let s = sheet(text);
        assert_eq!(s.data().len(), rows);
        assert_eq!(s.plot.points(0), points);
    }
    println!("Expected chart coordinates/row count: baseline {old_correct}/8; current 8/8.");
    assert_eq!(old_correct, 2);
}

#[test]
#[ignore = "Repeated release-mode latency check. See validation/sheets.md."]
fn csv_successful_latency() {
    let mut csv = "t,v\n".to_owned();
    for i in 0..1024 {
        writeln!(&mut csv, "{i},{}", i * 3).unwrap();
    }
    let both = sheet(&csv);
    assert_eq!(both.plot.points(0).last(), Some(&Some([1023., 3069.])));
    let baseline = legacy::csv_trace(&csv).unwrap();
    assert_eq!(baseline.axes, ["t", "v"]);
    assert_eq!(baseline.points.last(), Some(&[1023., 3069.]));
    let old = || {
        black_box(legacy::csv_trace(black_box(&csv)).unwrap());
    };
    let new = || {
        black_box(sheet(black_box(&csv)));
    };
    let measure = |f: &dyn Fn()| {
        let start = Instant::now();
        for _ in 0..150 {
            f();
        }
        start.elapsed().as_micros() / 150
    };
    for trial in 0..5 {
        let (before, after) = if trial % 2 == 0 {
            (measure(&old), measure(&new))
        } else {
            let after = measure(&new);
            (measure(&old), after)
        };
        println!(
            "1024-row success, run {}: baseline {before} us; current {after} us",
            trial + 1
        );
    }
}

mod legacy {
    // Source copied from git show a7fc414:src/bin/desktop/preview.rs for reproducible qualification.
    pub(super) struct Trace {
        pub(super) axes: [String; 2],
        pub(super) points: Vec<[f64; 2]>,
    }
    pub(super) fn csv_trace(text: &str) -> Option<Trace> {
        let mut lines = text.lines();
        let (x, y) = lines.next()?.split_once(',')?;
        if [x, y]
            .iter()
            .any(|s| s.trim().is_empty() || s.len() > 80 || s.contains([',', '"']))
        {
            return None;
        }
        let mut points = Vec::new();
        for line in lines {
            let (a, b) = line.split_once(',')?;
            let x: f64 = a.trim().parse().ok()?;
            let y: f64 = b.trim().parse().ok()?;
            if !x.is_finite()
                || !y.is_finite()
                || points.len() >= 4096
                || points.last().is_some_and(|p: &[f64; 2]| x < p[0])
            {
                return None;
            }
            points.push([x, y]);
        }
        (points.len() > 1).then(|| Trace {
            axes: [x.trim().into(), y.trim().into()],
            points,
        })
    }
}

#[test]
fn change_chart_type_columns_and_cell_through_the_native_controls() {
    let bytes = b"seconds,volts,amps\n0,3,40\n5,12,15";
    let mut book = Workbook::new([
        Preview::Sheet(parse(bytes).unwrap()),
        Preview::Sheet(parse(bytes).unwrap()),
    ]);
    let ctx = egui::Context::default();

    let frame = |book: &mut Workbook, events: Vec<egui::Event>| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1100., 640.),
            )),
            events,
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                book.show(ui, [("main", "123456789"), ("test", "234567890")], 600.)
            });
        });
        output
            .shapes
            .into_iter()
            .filter_map(|shape| match shape.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.job.text.clone(), t.pos + t.galley.size() * 0.5))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let click = |book: &mut Workbook, label: &str| {
        let labels = frame(book, vec![]);
        let pos = labels
            .iter()
            .find(|(s, _)| s == label)
            .unwrap_or_else(|| panic!("Missing {label}: {labels:?}"))
            .1;
        frame(book, vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(
                book,
                vec![egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
            );
        }
    };
    assert!(!book.graph);
    click(&mut book, "40");
    assert_eq!(book.sides[0].sheet().unwrap().selected, Some((0, 2)));
    click(&mut book, "Chart");
    assert!(book.graph);
    click(&mut book, "Line");
    click(&mut book, "Scatter");
    assert!(book.style == Style::Scatter);
    click(&mut book, "Scatter");
    click(&mut book, "Column");
    assert!(book.style == Style::Bar);
    click(&mut book, "volts");
    click(&mut book, "C · amps");
    assert_eq!(book.sides[0].sheet().unwrap().y, vec![1, 2]);
    assert_eq!(book.sides[1].sheet().unwrap().y, vec![1]);
    click(&mut book, "2 series");
    click(&mut book, "seconds");
    click(&mut book, "Row number");
    assert_eq!(
        book.sides[0].sheet().unwrap().plot.points(1),
        &[Some([1., 40.]), Some([2., 15.])]
    );
    click(&mut book, "Sheets");
    assert!(!book.graph);
    assert_eq!(book.sides[0].sheet().unwrap().selected, Some((0, 2)));
}
