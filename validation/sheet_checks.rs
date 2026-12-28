//! Reading tables, and what is said about two of them.
use super::*;

fn sheet(text: &str) -> Sheet {
    Sheet::new(parse(text.as_bytes()).unwrap())
}
fn book(sides: [Option<&str>; 2]) -> Workbook {
    Workbook::new(sides.map(|s| {
        s.map_or(Preview::Absent, |text| {
            Preview::Sheet(parse(text.as_bytes()).unwrap())
        })
    }))
}

#[test]
fn columns_and_rows_keep_what_a_spreadsheet_wrote() {
    let s = sheet("\u{feff}case,result V,notes\r\n\"warm, run\",1.25,\"first\r\nsecond\"\r\n\"cold \"\"A\"\"\",,ok\r\nrecord,7\r\n");
    assert!(s.header);
    assert_eq!(s.labels(), ["case", "result V", "notes"]);
    let first: Vec<&str> = s.data()[0].iter().collect();
    assert_eq!(first, ["warm, run", "1.25", "first\r\nsecond"]);
    assert_eq!(s.data()[1].get(0), Some("cold \"A\""));
    assert_eq!(s.values(1), [Some(1.25), None, Some(7.)]);
    assert_eq!(s.numeric, [false, true, false]);
    assert!(parse(&[0xff, b',', b'x']).is_err());
    assert_eq!(sheet("t;v\n1;2\n").labels(), ["t", "v"], "with semicolons");
    assert!(sheet("A,B").data().is_empty() && sheet("").data().is_empty());
}

#[test]
fn curves_start_with_what_only_grows() {
    let b = book([None, Some("time (s),out (V)\n0,0\n1,0.632\n2,0.8\n")]);
    assert!(b.graph);
    assert_eq!(
        (b.x.as_deref(), b.y.as_slice()),
        (Some("time (s)"), &["out (V)".to_owned()][..])
    );
    assert_eq!(
        b.plot.points(0),
        &[Some([0., 0.]), Some([1., 0.632]), Some([2., 0.8])]
    );
    let list = book([None, Some("part,count\nR1,3\nC1,2\nC2,4\n")]);
    assert!(!list.graph, "a list of parts is read as rows");
    let gaps = book([Some("s,y\n2,12\n3,\n4,7\n5,x\n6,1\n"), None]);
    assert_eq!(
        gaps.plot.points(0),
        &[Some([2., 12.]), None, Some([4., 7.]), None, Some([6., 1.])]
    );
}

#[test]
fn differences_are_said_in_numbers() {
    let rows = |a: &str, b: &str| -> Vec<(String, String, String, String)> {
        let text = |v: &Option<String>| v.clone().unwrap_or("-".into());
        differ(&sheet(a), &sheet(b), Some("t"))
            .iter()
            .map(|r| {
                (
                    r.item.clone(),
                    r.what.clone(),
                    text(&r.values[0]),
                    text(&r.values[1]),
                )
            })
            .collect()
    };
    let row = |a: &str, b: &str, c: &str, d: &str| {
        (a.to_owned(), b.to_owned(), c.to_owned(), d.to_owned())
    };
    assert_eq!(
        rows("t,v\n0,1\n1,5\n2,3\n", "t,v\n0,1\n1,9\n2,3\n"),
        [
            row("v", "Furthest apart at t 1", "5", "9"),
            row("v", "Highest", "5", "9")
        ]
    );
    // Another step width: the curve is compared at the same times and not in the same rows.
    assert_eq!(
        rows("t,v\n0,0\n2,2\n4,4\n", "t,v\n0,0\n1,1\n2,2\n3,3\n4,4\n"),
        [row("Table", "Rows", "3", "5")]
    );
    assert_eq!(
        rows("t,v,w\n0,1,7\n", "t,v,u\n0,1,8\n"),
        [
            row("w", "Column", "1 values", "-"),
            row("u", "Column", "-", "1 values")
        ]
    );
    assert!(
        rows("t,v\n0,1\n", "t,v\n0,1.0\n").is_empty(),
        "another way to write the same number"
    );
}

#[test]
fn rows_stand_below_each_other() {
    let s = sheet("part,count\nR1,3\nC100,12\n");
    assert_eq!(s.lines(), "part   count\nR1         3\nC100      12\n");
}

#[test]
fn very_large_tables_stay_within_their_limits() {
    let long = sheet(&format!("a,b\n{}", "1,2\n".repeat(MAX_ROWS + 5)));
    assert_eq!(
        (long.table.total_rows, long.table.rows.len()),
        (MAX_ROWS + 6, MAX_ROWS)
    );
    let wide = vec!["1"; MAX_COLS + 3].join(",");
    let wide = sheet(&format!("{wide}\n").repeat(MAX_CELLS / MAX_COLS + 9));
    assert_eq!(wide.table.width, MAX_COLS);
    assert!(wide.table.rows.len() * MAX_COLS <= MAX_CELLS);
}
