use hpfn::{
    io::{emit, parse_instance},
    shelf::solve,
    validate::{Mode, validate},
};

#[test]
fn circles_use_square_boxes_and_keep_complete_sets() {
    let i =
        parse_instance(r#"{"L":23,"W":11,"pieces":[{"id":"C","quantity":2,"radius":5}]}"#).unwrap();
    let s = solve(&i);
    let r = validate(&i, &emit(&i, &s), Mode::Strict).unwrap();
    assert_eq!((r.n_valid, r.ne), (1, 0));
    assert!((r.min_gap - 1.001).abs() < 1e-10);
}

#[test]
fn rotated_rectangle_with_collinear_point_and_offset_origin() {
    // Edge lengths 15 and 5. Its original 15 x 13 box cannot fit.
    let i=parse_instance(r#"{"L":17,"W":7,"pieces":[{"id":"A","quantity":1,"vertices":[[20,30],[24,33],[32,39],[29,43],[17,34]]}]}"#).unwrap();
    assert_eq!(i.set_area(), 75.);
    let s = solve(&i);
    let r = validate(&i, &emit(&i, &s), Mode::Strict).unwrap();
    assert_eq!((r.n_valid, r.ne), (1, 0));
}

#[test]
fn tall_sheet_uses_quarter_turn() {
    let i=parse_instance(r#"{"L":6,"W":20,"pieces":[{"id":"A","quantity":1,"vertices":[[0,0],[17,0],[17,3],[0,3]]}]}"#).unwrap();
    assert_eq!(solve(&i).placements.len(), 1);
}

#[test]
fn rejects_ambiguous_piece() {
    assert!(parse_instance(r#"{"L":6,"W":20,"pieces":[{"id":"A","quantity":1,"radius":1,"vertices":[[0,0],[1,0],[0,1]]}]}"#).is_err());
}

#[test]
fn training_set_count() {
    let mut total = 0;
    for k in 0..1000 {
        let i = hpfn::io::read_instance(format!("data/train/set_{k:06}.json")).unwrap();
        let s = solve(&i);
        total += s.placements.iter().map(|p| p.set_id).max().unwrap_or(0);
    }
    println!("training sets = {total}");
    assert!(total >= 14800);
}

#[test]
fn expired_deadline_preserves_a_valid_empty_answer() {
    let i = hpfn::io::read_instance("data/train/set_000000.json").unwrap();
    let s = hpfn::shelf::solve_until(&i, Some(std::time::Instant::now()));
    let report = validate(&i, &emit(&i, &s), Mode::Strict).unwrap();
    assert_eq!((report.n_total, report.ne), (0, 0));
}
