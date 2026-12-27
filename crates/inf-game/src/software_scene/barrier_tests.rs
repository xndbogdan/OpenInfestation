//! Unit tests for the beams Vulkan draws.

use super::*;
use crate::object_runtime::{barrier_beam_width, barrier_beams};

const PROJECTION: ModelProjection = ModelProjection {
    focal: [512, 512],
    viewport: [1024, 768],
    center: [512, 384],
    fade: [4000, 8000],
};

/// With both ends well before the eye, one part, where retail draws it: to
/// the pixels its whole numbers lose. Its sides meet on the line between the
/// ends, and the raster cuts each (from its second corner to its fourth)
/// from the nearer end's middle to the farther end's edge.
#[test]
fn a_beam_before_the_eye_draws_where_retails_does() {
    let ends = [[-300.0, 40.0, 900.0], [700.0, -120.0, 2400.0]];
    let parts = beam_parts(ends, &PROJECTION);
    let [one, other] = &parts[..] else {
        panic!("{} parts", parts.len());
    };
    assert_eq!([one.along, other.along], [[1.0, 0.0]; 2]);
    assert_eq!([one.across, other.across], [[0.5, 0.0], [0.5, 1.0]]);
    let line =
        ends.map(|[x, y, depth]| [512.0 + 512.0 * x / depth, 384.0 - 512.0 * y / depth, depth]);
    for side in [one, other] {
        assert_eq!([side.corners[1], side.corners[0]], line);
    }
    let [post, bolt] = line.map(|[x, y, depth]| {
        let xy = u32::from(x.round() as u16) | (u32::from(y.round() as u16) << 16);
        let depth = depth as i32;
        let clip = 0x12;
        let fog = Some(0);
        (
            BarrierProjected {
                xy,
                depth,
                clip,
                fog,
            },
            barrier_beam_width(512, depth),
        )
    });
    let retail = barrier_beams(&[post, post], bolt.0, bolt.1).unwrap();
    let outer = [
        one.corners[2],
        one.corners[3],
        other.corners[3],
        other.corners[2],
    ];
    for (corner, exact) in retail[0].corners.iter().zip(outer) {
        let [x, y] = [corner.xy as i16, (corner.xy >> 16) as i16].map(f64::from);
        assert!((x - exact[0]).abs() < 2.0 && (y - exact[1]).abs() < 2.0);
        assert_eq!(f64::from(corner.depth), exact[2]);
    }
}

/// One that passes the eye keeps all of it before the eye, and the same
/// wherever behind the eye it ends; one wholly behind draws nothing.
#[test]
fn a_beam_that_passes_the_eye_keeps_what_lies_before_it() {
    let post = [-300.0, 40.0, 1000.0];
    let past = |share: f64| -> [f64; 3] {
        let end = [500.0, -60.0, -1000.0];
        std::array::from_fn(|axis| post[axis] + share * (end[axis] - post[axis]))
    };
    let [near, far] = [0.6, 1.0].map(|share| (share, beam_parts([post, past(share)], &PROJECTION)));
    for (share, parts) in [&near, &far] {
        let along: Vec<_> = parts
            .iter()
            .map(|part| part.along.map(|at| at * share))
            .collect();
        let expected = [[0.0, 0.404], [0.0, 0.404], [0.404, 0.468], [0.404, 0.468]];
        assert_eq!(along.len(), 4, "{along:?}");
        for (at, expected) in along.concat().into_iter().zip(expected.concat()) {
            assert!((at - expected).abs() < 1.0e-9, "{along:?}");
        }
    }
    for (near, far) in near.1.iter().zip(&far.1) {
        for (near, far) in near.corners.concat().iter().zip(far.corners.concat()) {
            assert!((near - far).abs() < 1.0e-6);
        }
    }
    assert!(beam_parts([past(0.6), past(1.0)], &PROJECTION).is_empty());
}
