use metal::{Params, SPECS};

#[test]
fn controls_start_inside_their_ranges() {
    assert_eq!(SPECS.len(), 24);
    let mut p = Params::default();
    p.check().unwrap();
    for s in SPECS {
        assert_eq!(p.get(s.id), Some(s.start));
        for bad in [s.min - 1., s.max + 1., f32::NAN] {
            assert!(p.set(s.id, bad));
            assert!(p.check().is_err(), "{} {bad}", s.id);
        }
        p.set(s.id, s.start);
    }
}
