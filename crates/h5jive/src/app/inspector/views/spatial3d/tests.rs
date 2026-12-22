use super::*;

#[test]
fn ticks_stay_visible_and_inward_on_all_axes_for_thin_and_rotated_volumes() {
    let bounds = [[-0.5, 0.5]; 3];
    let center = [400.0, 300.0];
    for scale in [[200., 180., 120.], [0.2, 200., 300.]] {
        for (yaw, pitch) in [(0., 0.), (0.65, 0.45), (-1.2, 0.8), (1.57, -0.6)] {
            let rotation = VolumeRotation::from_angles(yaw, pitch);
            let origin = front_axis_corner(rotation, [0.5; 3], bounds);
            for slot in 0..3 {
                let mut end = origin;
                end[slot] = -origin[slot];
                let from = project_rotated(origin, center, scale, rotation).0;
                let to = project_rotated(end, center, scale, rotation).0;
                let outward = axis_label_direction(from, to, center);
                let mut point = origin;
                point[slot] = 0.0;
                let screen = project_rotated(point, center, scale, rotation).0;
                let tip = inward_axis_tick_tip(screen, outward, 7.0);
                let delta = [tip[0] - screen[0], tip[1] - screen[1]];
                assert!((delta[0].hypot(delta[1]) - 7.0).abs() < 0.0001);
                assert!(delta[0] * outward[0] + delta[1] * outward[1] < 0.0);
            }
        }
    }
}

#[test]
fn tick_labels_stay_on_the_exterior_side_of_their_axes() {
    let measure = |text: &str| {
        [
            text.lines().map(str::len).max().unwrap_or(0) as f32 * 7.0,
            text.lines().count() as f32 * 16.0,
        ]
    };
    let label = "12345.67\ncoordinate value";
    let axis_label = "X: coordinate";
    let screen_center = [400.0, 300.0];
    let shape = [20, 40, 80];
    let full = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    let mut cropped = full.clone();
    cropped.ranges = vec![[4, 7], [31, 79], [7, 14]];
    for slice in [full, cropped] {
        let bounds = volume_visible_bounds(&slice, &shape);
        let pivot = volume_visible_center(&slice, &shape);
        for scale in [
            [200.0, 180.0, 120.0],
            [0.2, 200.0, 300.0],
            [40.0, 80.0, 160.0],
        ] {
            for rotation in [
                VolumeRotation::identity(),
                VolumeRotation::from_angles(0.65, 0.45),
                VolumeRotation::from_angles(-1.2, 0.8),
                VolumeRotation::from_angles(1.57, -0.6),
                VolumeRotation::from_angles(-2.9, 0.94),
            ] {
                let center = volume_projection_center(screen_center, pivot, scale, rotation);
                let hull = projected_volume_hull(bounds, center, scale, rotation);
                let visible_screen = project_rotated(pivot, center, scale, rotation).0;
                let origin = front_axis_corner(rotation, [0.5; 3], bounds);
                let mut axis_edges = [[0.0; 2]; 3];
                let mut axis_midpoints = [[0.0; 2]; 3];
                for slot in 0..slice.visible_count() {
                    let mut end = origin;
                    end[slot] = if origin[slot] == bounds[slot][0] {
                        bounds[slot][1]
                    } else {
                        bounds[slot][0]
                    };
                    let from = project_rotated(origin, center, scale, rotation).0;
                    let to = project_rotated(end, center, scale, rotation).0;
                    axis_edges[slot] = [to[0] - from[0], to[1] - from[1]];
                    axis_midpoints[slot] = [(from[0] + to[0]) * 0.5, (from[1] + to[1]) * 0.5];
                }
                let mut marks = Vec::new();
                let mut tick_checks = Vec::new();
                let mut axis_name_checks = Vec::new();
                for element in
                    volume_axis_elements(&slice, &shape, bounds, rotation, [0.5; 3], center, scale)
                {
                    match element {
                        VolumeAxisElement::Line { .. } => {}
                        VolumeAxisElement::AxisName {
                            point,
                            outward,
                            slot,
                            ..
                        } => {
                            marks.push(AxisMark::AxisName {
                                point,
                                outward,
                                label: axis_label.into(),
                            });
                            axis_name_checks.push((marks.len() - 1, outward, slot));
                        }
                        VolumeAxisElement::Tick {
                            point,
                            outward,
                            slot,
                            index,
                        } => {
                            marks.push(AxisMark::Tick { point, outward });
                            marks.push(AxisMark::Text {
                                point,
                                outward,
                                label: label.into(),
                            });
                            let screen = project_rotated(point, center, scale, rotation).0;
                            tick_checks.push((marks.len() - 1, screen, outward, slot, index));
                        }
                    }
                }
                let positions =
                    axis_label_positions(&marks, center, scale, rotation, &hull, 6.0, measure);
                for (mark_index, outward, slot) in axis_name_checks {
                    let label_position = positions[mark_index].unwrap();
                    let size = measure(axis_label);
                    let label_center = [
                        label_position[0] + size[0] * 0.5,
                        label_position[1] + size[1] * 0.5,
                    ];
                    assert!(
                        !point_in_convex_polygon(&hull, label_center),
                        "axis name center entered the volume hull at slot {slot}, scale {scale:?}"
                    );
                    for corner in [
                        label_position,
                        [label_position[0] + size[0], label_position[1]],
                        [label_position[0], label_position[1] + size[1]],
                        [label_position[0] + size[0], label_position[1] + size[1]],
                    ] {
                        assert!(
                            (corner[0] - axis_midpoints[slot][0]) * outward[0]
                                + (corner[1] - axis_midpoints[slot][1]) * outward[1]
                                > 0.0,
                            "axis name crossed its axis at slot {slot}, scale {scale:?}"
                        );
                    }
                }
                for (mark_index, tick_screen, outward, slot, index) in tick_checks {
                    let edge = axis_edges[slot];
                    let edge_length = edge[0].hypot(edge[1]);
                    let center_offset = [
                        axis_midpoints[slot][0] - visible_screen[0],
                        axis_midpoints[slot][1] - visible_screen[1],
                    ];
                    let center_offset_length = center_offset[0].hypot(center_offset[1]);
                    if edge_length >= 0.5 {
                        assert!(
                            (outward[0] * edge[0] + outward[1] * edge[1]).abs() < 1e-4,
                            "outward is not perpendicular to axis {slot}"
                        );
                        assert!(
                            outward[0] * center_offset[0] + outward[1] * center_offset[1] >= -1e-4,
                            "outward points toward the visible volume center at slot {slot}"
                        );
                    } else if center_offset_length >= 0.5 {
                        assert!(
                            (outward[0] - center_offset[0] / center_offset_length).abs() < 1e-4
                                && (outward[1] - center_offset[1] / center_offset_length).abs()
                                    < 1e-4,
                            "edge-on axis {slot} does not point away from the visible center"
                        );
                    }

                    let label_position = positions[mark_index].unwrap();
                    let size = measure(label);
                    let corners = [
                        label_position,
                        [label_position[0] + size[0], label_position[1]],
                        [label_position[0], label_position[1] + size[1]],
                        [label_position[0] + size[0], label_position[1] + size[1]],
                    ];
                    for corner in corners {
                        assert!(
                            (corner[0] - tick_screen[0]) * outward[0]
                                + (corner[1] - tick_screen[1]) * outward[1]
                                > 0.0,
                            "tick label crossed its axis at slot {slot}, index {index}, scale {scale:?}"
                        );
                    }
                    let minimum_outward = corners
                        .into_iter()
                        .map(|corner| {
                            (corner[0] - tick_screen[0]) * outward[0]
                                + (corner[1] - tick_screen[1]) * outward[1]
                        })
                        .fold(f32::INFINITY, f32::min);
                    assert!(
                        minimum_outward >= 2.0 - 1e-3,
                        "tick label did not stay beside its axis at slot {slot}, index {index}, scale {scale:?}"
                    );

                    let tip = inward_axis_tick_tip(tick_screen, outward, 7.0);
                    let delta = [tip[0] - tick_screen[0], tip[1] - tick_screen[1]];
                    assert!((delta[0].hypot(delta[1]) - 7.0).abs() < 0.0001);
                    assert!(
                        delta[0] * outward[0] + delta[1] * outward[1] < 0.0,
                        "tick stroke does not point inward at slot {slot}, index {index}"
                    );
                }
            }
        }
    }

    // S5P radiance is much longer than its ground-pixel and spectral thickness.
    // Its X and Y axes share a near corner that projects inside the silhouette;
    // hull ray exits used to slide those labels to the opposite cross-section edge.
    let shape = [1, 3736, 450, 497];
    let slice = VolumeSlice::new(&shape, true, PinnedDefault::Middle);
    let bounds = volume_visible_bounds(&slice, &shape);
    let viewport = [900.0_f32, 600.0_f32];
    let base_scale = viewport[0].min(viewport[1]) * 0.53;
    let scale = volume_axis_ratios(&slice, &shape).map(|ratio| base_scale * ratio);
    let rotation = VolumeRotation::from_angles(0.65, 0.45);
    let center = volume_projection_center(
        [viewport[0] * 0.5, viewport[1] * 0.5],
        volume_visible_center(&slice, &shape),
        scale,
        rotation,
    );
    let hull = projected_volume_hull(bounds, center, scale, rotation);
    let mut marks = Vec::new();
    let mut tick_checks = Vec::new();
    for element in volume_axis_elements(&slice, &shape, bounds, rotation, [0.5; 3], center, scale) {
        let VolumeAxisElement::Tick {
            point,
            outward,
            slot,
            index,
        } = element
        else {
            continue;
        };
        let screen = project_rotated(point, center, scale, rotation).0;
        marks.push(AxisMark::Text {
            point,
            outward,
            label: label.into(),
        });
        tick_checks.push((marks.len() - 1, screen, outward, slot, index));
    }
    for slot in 0..slice.visible_count() {
        assert!(tick_checks
            .iter()
            .any(|(_, _, _, tick_slot, _)| *tick_slot == slot));
    }
    let positions = axis_label_positions(&marks, center, scale, rotation, &hull, 6.0, measure);
    for &(mark_index, tick_screen, outward, slot, index) in &tick_checks {
        assert!(
            point_in_convex_polygon(&hull, tick_screen),
            "expected S5P axis {slot} tick {index} to project inside the hull"
        );
        let label_position = positions[mark_index].unwrap();
        let size = measure(label);
        let corners = [
            label_position,
            [label_position[0] + size[0], label_position[1]],
            [label_position[0], label_position[1] + size[1]],
            [label_position[0] + size[0], label_position[1] + size[1]],
        ];
        let minimum_outward = corners
            .into_iter()
            .map(|corner| {
                (corner[0] - tick_screen[0]) * outward[0]
                    + (corner[1] - tick_screen[1]) * outward[1]
            })
            .fold(f32::INFINITY, f32::min);
        assert!(
            minimum_outward >= 2.0 - 1e-3,
            "S5P axis {slot} tick {index} label slid away from its axis"
        );
    }
    let size = measure(label);
    for first in 0..tick_checks.len() {
        let (_, _, _, slot_a, index_a) = tick_checks[first];
        let a = positions[tick_checks[first].0].unwrap();
        for second in first + 1..tick_checks.len() {
            let (_, _, _, slot_b, index_b) = tick_checks[second];
            let b = positions[tick_checks[second].0].unwrap();
            assert!(
                a[0] + size[0] + 6.0 <= b[0] + 1e-3
                    || b[0] + size[0] + 6.0 <= a[0] + 1e-3
                    || a[1] + size[1] + 6.0 <= b[1] + 1e-3
                    || b[1] + size[1] + 6.0 <= a[1] + 1e-3,
                "S5P tick labels overlap: slot {slot_a} index {index_a} and slot {slot_b} index {index_b}"
            );
        }
    }
}

#[test]
fn volume_axes_share_the_user_facing_origin_after_rotation() {
    let shape = [10, 20, 80];
    let mut slice = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    slice.ranges = vec![[2, 7], [5, 18], [10, 69]];
    let bounds = volume_visible_bounds(&slice, &shape);
    let scale = [400.0, 320.0, 280.0];
    let center = [500.0, 350.0];
    let mut origins = Vec::new();
    for rotation in [
        VolumeRotation::from_angles(0.65, 0.45),
        VolumeRotation::from_angles(-1.2, 0.8),
        VolumeRotation::from_angles(-2.9, 0.94),
        VolumeRotation::from_angles(std::f32::consts::PI + 0.65, -0.45),
    ] {
        let expected = front_axis_corner(rotation, [0.5; 3], bounds);
        let depth = project_rotated(expected, center, scale, rotation).1;
        for mask in 0..8 {
            let other = std::array::from_fn(|axis| bounds[axis][(mask >> axis) & 1]);
            assert!(
                depth + 1e-5 >= project_rotated(other, center, scale, rotation).1,
                "shared axis origin is not the camera-facing corner"
            );
        }
        let elements =
            volume_axis_elements(&slice, &shape, bounds, rotation, [0.5; 3], center, scale);
        for slot in 0..slice.visible_count() {
            let axis = slice.axes[slot].unwrap();
            let [first, last] = slice.ranges[axis];
            let starts_at_origin = elements.iter().any(|element| match element {
                VolumeAxisElement::Line { from, to, .. } => (0..3).all(|axis| {
                    if axis == slot {
                        (to[axis] - from[axis]).abs() > 1e-6
                    } else {
                        (from[axis] - expected[axis]).abs() < 1e-6
                            && (to[axis] - from[axis]).abs() < 1e-6
                    }
                }),
                _ => false,
            });
            assert!(
                starts_at_origin,
                "axis {slot} does not start at the user-facing shared origin"
            );
            let origin_index = if (expected[slot] - bounds[slot][0]).abs() < 1e-6 {
                last
            } else {
                first
            };
            let origin_tick = elements
                .iter()
                .find_map(|element| match element {
                    VolumeAxisElement::Tick {
                        point,
                        slot: tick_slot,
                        index,
                        ..
                    } if *tick_slot == slot && *index == origin_index => Some(*point),
                    _ => None,
                })
                .expect("origin tick");
            for other in 0..3 {
                if other != slot {
                    assert_eq!(origin_tick[other], expected[other]);
                }
            }
            let half_voxel = 0.5 / shape[axis] as f32;
            assert!(
                (origin_tick[slot] - expected[slot]).abs() <= half_voxel + 1e-5,
                "axis {slot} origin tick is not beside the shared user-facing corner"
            );
        }
        origins.push(expected);
    }
    let low_corner = std::array::from_fn(|axis| bounds[axis][0]);
    let high_corner = std::array::from_fn(|axis| bounds[axis][1]);
    assert!(origins.iter().any(|&origin| origin == low_corner));
    assert!(origins.iter().any(|&origin| origin == high_corner));
    assert!(
        origins
            .iter()
            .any(|&origin| origin != low_corner && origin != high_corner),
        "expected mixed rotations to flip only the axes facing the camera"
    );
}

#[test]
fn axes_flip_their_origin_to_the_maximum_end_when_facing_the_user() {
    let shape = [10, 20, 80];
    let mut slice = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    slice.ranges = vec![[2, 7], [5, 18], [10, 69]];
    let bounds = volume_visible_bounds(&slice, &shape);
    let scale = [400.0, 320.0, 280.0];
    let center = [500.0, 350.0];
    let rotation = VolumeRotation::from_angles(std::f32::consts::PI + 0.65, -0.45);
    let origin = front_axis_corner(rotation, [0.5; 3], bounds);
    assert_eq!(origin, std::array::from_fn(|axis| bounds[axis][0]));
    let elements = volume_axis_elements(&slice, &shape, bounds, rotation, [0.5; 3], center, scale);
    for slot in 0..slice.visible_count() {
        let axis = slice.axes[slot].unwrap();
        let [first, last] = slice.ranges[axis];
        let tick = |index: usize| {
            elements.iter().find_map(|element| match element {
                VolumeAxisElement::Tick {
                    point,
                    slot: tick_slot,
                    index: tick_index,
                    ..
                } if *tick_slot == slot && *tick_index == index => Some(*point),
                _ => None,
            })
        };
        let origin_tick = tick(last).expect("maximum-index origin tick");
        let opposite_tick = tick(first).expect("minimum-index opposite tick");
        let half_voxel = 0.5 / shape[axis] as f32;
        assert!(
            (origin_tick[slot] - origin[slot]).abs() <= half_voxel + 1e-5,
            "axis {slot} did not flip its origin to the user-facing maximum end"
        );
        assert!(
            (opposite_tick[slot] - origin[slot]).abs() > half_voxel,
            "axis {slot} kept its origin at the opposite end"
        );
    }
}

#[test]
fn shared_origin_tick_labels_relax_without_overlapping() {
    let measure = |text: &str| {
        [
            text.lines().map(str::len).max().unwrap_or(0) as f32 * 7.0,
            text.lines().count() as f32 * 16.0,
        ]
    };
    let label = "0.000 (coordinate value)";
    let shape = [10, 10, 10];
    let slice = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    let bounds = volume_visible_bounds(&slice, &shape);
    let scale = [220.0, 200.0, 180.0];
    let screen_center = [400.0, 300.0];
    for rotation in [
        VolumeRotation::from_angles(0.65, 0.45),
        VolumeRotation::from_angles(-2.9, 0.94),
    ] {
        let center = volume_projection_center(
            screen_center,
            volume_visible_center(&slice, &shape),
            scale,
            rotation,
        );
        let hull = projected_volume_hull(bounds, center, scale, rotation);
        let origin = front_axis_corner(rotation, [0.5; 3], bounds);
        let mut marks = Vec::new();
        let mut checks = Vec::new();
        for element in
            volume_axis_elements(&slice, &shape, bounds, rotation, [0.5; 3], center, scale)
        {
            if let VolumeAxisElement::Tick {
                point,
                outward,
                slot,
                index,
            } = element
            {
                let screen = project_rotated(point, center, scale, rotation).0;
                marks.push(AxisMark::Text {
                    point,
                    outward,
                    label: label.into(),
                });
                checks.push((marks.len() - 1, screen, outward, slot, index));
            }
        }
        let positions = axis_label_positions(&marks, center, scale, rotation, &hull, 6.0, measure);
        let size = measure(label);
        let mut origin_labels = Vec::new();
        let mut rects = Vec::new();
        for &(mark_index, tick_screen, outward, slot, index) in &checks {
            let position = positions[mark_index].unwrap();
            let corners = [
                position,
                [position[0] + size[0], position[1]],
                [position[0], position[1] + size[1]],
                [position[0] + size[0], position[1] + size[1]],
            ];
            let minimum_outward = corners
                .iter()
                .map(|corner| {
                    (corner[0] - tick_screen[0]) * outward[0]
                        + (corner[1] - tick_screen[1]) * outward[1]
                })
                .fold(f32::INFINITY, f32::min);
            assert!(
                minimum_outward >= 2.0 - 1e-3,
                "tick label crossed its axis at slot {slot}, index {index}"
            );
            rects.push((slot, index, position, size));
            let [first, last] = slice.ranges[slice.axes[slot].unwrap()];
            let origin_index = if (origin[slot] - bounds[slot][0]).abs() < 1e-6 {
                last
            } else {
                first
            };
            if index == origin_index {
                origin_labels.push((position, minimum_outward));
            }
        }
        assert_eq!(origin_labels.len(), 3);
        assert!(
            origin_labels
                .iter()
                .any(|(_, minimum_outward)| *minimum_outward > 2.0 + 0.5),
            "origin labels did not need relaxation"
        );
        for first in 0..rects.len() {
            for second in first + 1..rects.len() {
                let (slot_a, index_a, a, a_size) = rects[first];
                let (slot_b, index_b, b, b_size) = rects[second];
                assert!(
                    a[0] + a_size[0] + 6.0 <= b[0] + 1e-3
                        || b[0] + b_size[0] + 6.0 <= a[0] + 1e-3
                        || a[1] + a_size[1] + 6.0 <= b[1] + 1e-3
                        || b[1] + b_size[1] + 6.0 <= a[1] + 1e-3,
                    "tick labels overlap: slot {slot_a} index {index_a} and slot {slot_b} index {index_b}"
                );
            }
        }
    }
}

#[test]
fn axis_names_clear_all_measured_tick_labels_and_other_axis_names() {
    let bounds = [[-0.5, 0.5]; 3];
    let center = [400., 300.];
    let measure = |text: &str| {
        [
            text.lines().map(str::len).max().unwrap_or(0) as f32 * 7.,
            text.lines().count() as f32 * 16.,
        ]
    };
    for scale in [[200., 180., 120.], [0.2, 200., 300.], [20., 10., 5.]] {
        for (yaw, pitch) in [(0., 0.), (0.65, 0.45), (-1.2, 0.8), (1.57, -0.6)] {
            let rotation = VolumeRotation::from_angles(yaw, pitch);
            let origin = front_axis_corner(rotation, [0.5; 3], bounds);
            let hull = projected_volume_hull(bounds, center, scale, rotation);
            let mut marks = Vec::new();
            for slot in 0..3 {
                let mut end = origin;
                end[slot] = -origin[slot];
                let outward = axis_label_direction(
                    project_rotated(origin, center, scale, rotation).0,
                    project_rotated(end, center, scale, rotation).0,
                    center,
                );
                for fraction in [0., 0.5, 1.] {
                    let mut point = origin;
                    point[slot] = origin[slot] + fraction * (end[slot] - origin[slot]);
                    marks.push(AxisMark::Text {
                        point,
                        outward,
                        label: "12345.67\ncoordinate value".into(),
                    });
                }
                // Force the old worst case: title and final tick share an anchor.
                marks.push(AxisMark::AxisName {
                    point: end,
                    outward,
                    label: format!("{}: longitude", ["X", "Y", "Z"][slot]),
                });
            }
            for gap in [0., 6., 12.] {
                let positions =
                    axis_label_positions(&marks, center, scale, rotation, &hull, gap, measure);
                for (i, mark) in marks.iter().enumerate() {
                    let AxisMark::AxisName { label, .. } = mark else {
                        continue;
                    };
                    let a = positions[i].unwrap();
                    let size = measure(label);
                    for (j, other) in marks.iter().enumerate() {
                        if i == j {
                            continue;
                        }
                        let (AxisMark::Text { label, .. } | AxisMark::AxisName { label, .. }) =
                            other
                        else {
                            continue;
                        };
                        let b = positions[j].unwrap();
                        let other_size = measure(label);
                        assert!(
                            a[0] + size[0] + gap <= b[0]
                                || b[0] + other_size[0] + gap <= a[0]
                                || a[1] + size[1] + gap <= b[1]
                                || b[1] + other_size[1] + gap <= a[1],
                            "overlap at yaw {yaw}, pitch {pitch}, scale {scale:?}, gap {gap}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn axis_tick_labels_stay_outside_the_projected_tick() {
    let screen = [150.0, 50.0];
    let size = [60.0, 20.0];

    let right = axis_tick_label_position(screen, size, [1.0, 0.0], 2.0);
    assert!(right[0] >= screen[0] + 2.0);
    assert!((right[1] + size[1] * 0.5 - screen[1]).abs() < 0.001);

    let screen = [-50.0, 50.0];
    let left = axis_tick_label_position(screen, size, [-1.0, 0.0], 2.0);
    assert!(left[0] + size[0] <= screen[0] - 2.0 + 0.001);

    let screen = [50.0, -50.0];
    let up = axis_tick_label_position(screen, size, [0.0, -1.0], 2.0);
    assert!(up[1] + size[1] <= screen[1] - 2.0 + 0.001);
}

#[test]
fn axis_tick_labels_stay_beside_an_interior_tick() {
    let position = axis_tick_label_position([50.0, 50.0], [20.0, 10.0], [1.0, 0.0], 2.0);
    assert!((position[0] - 52.0).abs() < 1e-4);
    assert!((position[1] - 45.0).abs() < 1e-4);
}

#[test]
fn axis_label_direction_points_away_from_the_volume_center() {
    let from = [100.0, 50.0];
    let to = [100.0, 90.0];
    assert_eq!(axis_label_direction(from, to, [0.0, 50.0]), [1.0, 0.0]);
    assert_eq!(axis_label_direction(from, to, [200.0, 50.0]), [-1.0, 0.0]);
}

#[test]
fn z_axis_labels_stay_beside_the_rotated_axis() {
    let bounds = [[-0.5, 0.5]; 3];
    let scale = [200.0; 3];
    let center = [200.0, 150.0];
    let rotation = VolumeRotation::from_angles(0.65, 0.45);
    let origin = front_axis_corner(rotation, [0.5; 3], bounds);
    let mut end = origin;
    end[2] = if origin[2] == bounds[2][0] {
        bounds[2][1]
    } else {
        bounds[2][0]
    };
    let from_screen = project_rotated(origin, center, scale, rotation).0;
    let to_screen = project_rotated(end, center, scale, rotation).0;
    let outward = axis_label_direction(from_screen, to_screen, center);

    let mut tip = origin;
    tip[2] = 0.0;
    let direction = if origin[0] == bounds[0][1] { 1.0 } else { -1.0 };
    tip[0] += direction * 18.0 / scale[0].max(1.0);
    let screen = project_rotated(tip, center, scale, rotation).0;
    let size = [40.0, 20.0];
    let position = axis_tick_label_position(screen, size, outward, 2.0);

    for corner in [
        position,
        [position[0] + size[0], position[1]],
        [position[0], position[1] + size[1]],
        [position[0] + size[0], position[1] + size[1]],
    ] {
        assert!((corner[0] - screen[0]) * outward[0] + (corner[1] - screen[1]) * outward[1] > 0.0);
    }
}

#[test]
fn zoomed_volume_requests_only_visible_indices_and_pan_moves_the_request() {
    let shape = [512, 512, 512];
    let slice = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    let rotation = VolumeRotation::identity();
    let overview = visible_volume_slice(
        &slice,
        &shape,
        [400.0, 400.0],
        [200.0, 200.0],
        [220.0; 3],
        rotation,
    );
    assert_eq!(overview.ranges, slice.ranges);
    let zoomed = visible_volume_slice(
        &slice,
        &shape,
        [400.0, 400.0],
        [200.0, 200.0],
        [880.0; 3],
        rotation,
    );
    assert!(zoomed.ranges[0][1] - zoomed.ranges[0][0] < 384);
    assert!(zoomed.ranges[1][1] - zoomed.ranges[1][0] < 384);
    assert_eq!(zoomed.ranges[2], slice.ranges[2]);
    let panned = visible_volume_slice(
        &slice,
        &shape,
        [400.0, 400.0],
        [320.0, 200.0],
        [880.0; 3],
        rotation,
    );
    assert!(panned.ranges[0][0] > zoomed.ranges[0][0]);
}

#[test]
fn rotated_volume_crop_contains_every_projected_visible_voxel() {
    let shape = [64, 64, 64];
    let slice = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    let rotation = VolumeRotation::from_angles(0.7, 0.5);
    let size = [240.0, 220.0];
    let center = [120.0, 110.0];
    let scale = [900.0; 3];
    let crop = visible_volume_slice(&slice, &shape, size, center, scale, rotation);
    for x in 0..64 {
        for y in 0..64 {
            for z in 0..64 {
                let point = [x, y, z].map(|index| 0.5 - (index as f32 + 0.5) / 64.0);
                let screen = project_rotated(point, center, scale, rotation).0;
                if screen[0] >= 0.0
                    && screen[0] < size[0]
                    && screen[1] >= 0.0
                    && screen[1] < size[1]
                {
                    assert!((crop.ranges[0][0]..=crop.ranges[0][1]).contains(&x));
                    assert!((crop.ranges[1][0]..=crop.ranges[1][1]).contains(&y));
                    assert!((crop.ranges[2][0]..=crop.ranges[2][1]).contains(&z));
                }
            }
        }
    }
}

#[test]
fn near_face_projects_larger_than_far_face() {
    let center = [200.0, 150.0];
    let scale = [200.0; 3];
    let face_width = |z| {
        let left = project_rotated([-0.5, 0.0, z], center, scale, VolumeRotation::identity()).0[0];
        let right = project_rotated([0.5, 0.0, z], center, scale, VolumeRotation::identity()).0[0];
        right - left
    };
    assert!(face_width(0.5) > face_width(-0.5));
    assert!(face_width(0.5) / face_width(-0.5) > 1.15);
}
#[test]
fn planar_projections_look_along_the_remaining_axis() {
    let center = [0.0, 0.0];
    for (projection, in_plane) in [
        (VolumeProjection::Xy, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]),
        (VolumeProjection::Yz, [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]),
        (VolumeProjection::Zx, [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]),
    ] {
        let (yaw, pitch) = projection.angles();
        for point in in_plane {
            assert!(project(point, center, [1.0; 3], yaw, pitch).1.abs() < 1e-6);
        }
    }
}
#[test]
fn planar_axes_start_at_the_front_lower_left_corner() {
    for (projection, in_plane, depth_axis) in [
        (VolumeProjection::Xy, [0, 1], 2),
        (VolumeProjection::Yz, [1, 2], 0),
        (VolumeProjection::Zx, [2, 0], 1),
    ] {
        let (yaw, pitch) = projection.angles();
        let corner = projection.axis_corner();
        let (screen, depth) = project(corner, [0.0, 0.0], [1.0; 3], yaw, pitch);
        let mut right = false;
        let mut up = false;
        for axis in in_plane {
            let mut end = corner;
            end[axis] = -end[axis];
            let projected = project(end, [0.0, 0.0], [1.0; 3], yaw, pitch).0;
            let dx = projected[0] - screen[0];
            let dy = projected[1] - screen[1];
            right |= dx > 0.9 && dy.abs() < 1e-5;
            up |= dy < -0.9 && dx.abs() < 1e-5;
        }
        assert!(right && up, "{projection:?} axes must point right and up");
        let mut back = corner;
        back[depth_axis] = -back[depth_axis];
        assert!(depth > project(back, [0.0, 0.0], [1.0; 3], yaw, pitch).1);
    }
}
#[test]
fn volume_axes_follow_the_front_volume_corner_after_rotation() {
    for rotation in [
        VolumeRotation::identity(),
        VolumeRotation::from_angles(0.65, 0.45),
        VolumeRotation::from_angles(-1.2, 0.8),
        VolumeRotation::from_angles(2.1, -0.6),
    ] {
        let corner = front_axis_corner(rotation, [0.5; 3], [[-0.5, 0.5]; 3]);
        assert!(corner.iter().all(|value| value.abs() == 0.5));
        let depth = project_rotated(corner, [0.0; 2], [1.0; 3], rotation).1;
        for index in 0..8 {
            let other =
                std::array::from_fn(|axis| if index & (1 << axis) == 0 { -0.5 } else { 0.5 });
            assert!(depth + 1e-5 >= project_rotated(other, [0.0; 2], [1.0; 3], rotation).1);
        }
    }
}

#[test]
fn cropped_volume_axes_use_the_same_bounds_as_the_voxels() {
    let shape = [20, 40, 80];
    let mut slice = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    slice.ranges = vec![[0, 9], [10, 29], [40, 79]];
    let bounds = volume_visible_bounds(&slice, &shape);
    assert_eq!(bounds, [[0.0, 0.5], [-0.25, 0.25], [-0.5, 0.0]]);
    let rotation = VolumeRotation::from_angles(0.65, 0.45);
    let corner = front_axis_corner(rotation, [0.5; 3], bounds);
    for axis in 0..3 {
        assert!(bounds[axis].contains(&corner[axis]));
        assert!(corner[axis] == bounds[axis][0] || corner[axis] == bounds[axis][1]);
    }
}
#[test]
fn volume_auto_colors_ignore_extreme_outliers_and_special_values() {
    let mut values = (0..100).map(|value| value as f32).collect::<Vec<_>>();
    values.push(10_000.0);
    values.push(-10_000.0);
    let mut specials = vec![0; values.len()];
    specials[101] = 1;
    let range = volume_auto_color_range(&values, &specials, Some((0.0, 10_000.0))).unwrap();
    assert!(range.0 >= 4.0 && range.0 <= 6.0);
    assert!(range.1 >= 94.0 && range.1 <= 96.0);
    assert!(color_fraction(50.0, Some(range), false) > 0.4);
}
#[test]
fn volume_defaults_and_axis_swaps() {
    let mut slice = VolumeSlice::new(&[5, 6, 7, 8], true, PinnedDefault::Middle);
    assert_eq!(slice.hidden, Some(0));
    assert_eq!(slice.axes, [Some(1), Some(2), Some(3)]);
    assert_eq!(slice.pinned, 2);
    assign_volume_axis(&mut slice, 0, 3);
    assert_eq!(slice.axes, [Some(3), Some(2), Some(1)]);
    assert_eq!(slice.hidden, Some(0));
    assign_volume_axis(&mut slice, 3, 2);
    assert_eq!(slice.hidden, Some(2));
    assert_eq!(slice.axes, [Some(3), Some(0), Some(1)]);
}
#[test]
fn rectangular_volume_preserves_native_pixel_aspect() {
    let shape = [32, 145, 1024];
    let slice = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    let ratios = volume_axis_ratios(&slice, &shape);
    assert_eq!(ratios, [32.0 / 1024.0, 145.0 / 1024.0, 1.0]);
}

#[test]
fn decreasing_yaw_moves_the_front_of_the_volume_right() {
    let center = [100.0, 100.0];
    let front = [0.0, 0.0, 0.5];
    let before = project(front, center, [100.0; 3], 0.0, 0.0).0;
    let after = project(front, center, [100.0; 3], -0.1, 0.0).0;
    assert!(after[0] > before[0]);
}
#[test]
fn trackball_drag_orbits_at_center_and_rolls_at_edge() {
    let center = [50.0, 50.0];
    let orbit = VolumeRotation::identity().drag(center, [60.0, 50.0], center, 40.0);
    let front = project_rotated([0.0, 0.0, 1.0], center, [10.0; 3], orbit);
    assert!(front.0[0] > center[0]);

    let roll = VolumeRotation::identity().drag([90.0, 50.0], [50.0, 90.0], center, 40.0);
    let right = project_rotated([1.0, 0.0, 0.0], center, [10.0; 3], roll);
    assert!((right.0[0] - center[0]).abs() < 1e-5);
    assert!(right.0[1] > center[1]);
    assert!(right.1.abs() < 1e-5);

    let restored = roll.drag([50.0, 90.0], [90.0, 50.0], center, 40.0);
    let point = project_rotated([1.0, 0.0, 0.0], center, [10.0; 3], restored);
    assert!((point.0[0] - 60.0).abs() < 1e-5);
    assert!((point.0[1] - 50.0).abs() < 1e-5);
}

#[test]
fn translated_cropped_volume_rotates_around_its_visible_center() {
    let shape = [20, 40, 80];
    let mut slice = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    slice.ranges = vec![[0, 9], [10, 29], [40, 79]];
    let pivot = volume_visible_center(&slice, &shape);
    let screen_center = [240.0, 180.0];
    let scale = [40.0, 80.0, 160.0];
    for rotation in [
        VolumeRotation::identity(),
        VolumeRotation::from_angles(0.8, 0.4),
        VolumeRotation::from_angles(-1.1, 0.9),
    ] {
        let projection_center = volume_projection_center(screen_center, pivot, scale, rotation);
        let projected = project_rotated(pivot, projection_center, scale, rotation).0;
        assert!((projected[0] - screen_center[0]).abs() < 1e-4);
        assert!((projected[1] - screen_center[1]).abs() < 1e-4);
    }
}
#[test]
fn depth_shading_dims_farther_geometry_without_changing_opacity() {
    let shading = DepthShading::new(VolumeRotation::from_angles(0.65, 0.45), 0.45, [1.0; 3]);
    let limit = shading.limit;
    let color = [0.8, 0.6, 0.4, 0.25];
    let back = shading.shade(color, -limit);
    let front = shading.shade(color, limit);
    assert!(back[..3].iter().zip(front[..3].iter()).all(|(a, b)| a < b));
    assert_eq!(front, color);
    assert_eq!(back[3], color[3]);
}
#[test]
fn opacity_slider_spreads_low_values_over_a_useful_range() {
    assert_eq!(opacity_from_slider(0.0), 0.0);
    assert_eq!(opacity_from_slider(0.25), 0.0625);
    assert_eq!(opacity_from_slider(0.5), 0.25);
    assert_eq!(opacity_from_slider(0.75), 0.5625);
    assert_eq!(opacity_from_slider(1.0), 1.0);
}
#[test]
fn smaller_datasets_can_pin_one_axis() {
    let mut slice = VolumeSlice::new(&[4, 5, 6], false, PinnedDefault::Middle);
    assert_eq!(slice.axes, [Some(0), Some(1), Some(2)]);
    slice.set_hidden(true, PinnedDefault::Middle, &[4, 5, 6]);
    assert_eq!(slice.axes, [Some(0), Some(1), None]);
    assert_eq!(slice.hidden, Some(2));
    assert_eq!(slice.pinned, 3);
    assign_volume_axis(&mut slice, 2, 0);
    assert_eq!(slice.axes, [Some(2), Some(1), None]);
    assert_eq!(slice.hidden, Some(0));
    slice.set_hidden(false, PinnedDefault::Middle, &[4, 5, 6]);
    assert_eq!(slice.axes, [Some(2), Some(1), Some(0)]);
    assert_eq!(slice.hidden, None);
}

#[test]
fn exact_volume_preserves_every_native_cell_and_axis_order() {
    let path = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/arrays/space_demo.hdf5"
    ));
    let file = File::open(path).unwrap();
    let shape = [8, 32, 48, 16];
    let slice = VolumeSlice::new(&shape, true, PinnedDefault::Middle);
    let exact =
        load_exact_volume(&file, "/observations/time_spectral_cube_4d", &shape, &slice).unwrap();
    assert_eq!(exact.dimensions, [32, 48, 16]);
    assert_eq!(exact.values.len(), 32 * 48 * 16);
    for [x, y, z] in [[0, 0, 0], [15, 23, 8], [31, 47, 15]] {
        let source = file
            .region(
                "/observations/time_spectral_cube_4d",
                &[4, x, y, z],
                &[1, 1, 1, 1],
            )
            .unwrap();
        let index = x * exact.strides[0] + y * exact.strides[1] + z * exact.strides[2];
        assert_eq!(exact.values[index], source.data[0] as f32);
    }
}

#[cfg(test)]
#[test]
fn large_band_plane_uses_bounded_preview_above_one_million_pixels() {
    use hdf5_metno::File as H5File;

    let path = std::env::temp_dir().join(format!(
        "h5jive-volume-large-plane-{}-{}.h5",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let shape = [65, 1001, 1001];
    {
        let writer = H5File::create(&path).unwrap();
        writer
            .new_dataset::<f32>()
            .shape(shape)
            .chunk([1, 128, 128])
            .fill_value(42.0_f32)
            .create("reflectance")
            .unwrap();
    }
    let file = File::open(&path).unwrap();
    let slice = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    let volume = load_volume_data(&file, "/reflectance", &shape, &slice, 4_000).unwrap();
    let _ = std::fs::remove_file(&path);

    assert!(volume.sampled);
    assert!(volume.values.len() <= 4_000);
    assert_eq!(volume.values.len(), volume.specials.len());
    assert_eq!(
        volume.dimensions.iter().product::<usize>(),
        volume.values.len()
    );
    assert!(volume.dimensions.iter().all(|&length| length > 1));
    assert!(volume.values.iter().all(|&value| value == 42.0));
}

#[test]
fn s5p_large_radiance_uses_a_bounded_volume_preview_when_available() {
    let directory =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../mock_datasets/S5P");
    let Some(path) = std::fs::read_dir(directory).ok().and_then(|entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("S5P_OFFL_L1B_RA_BD3_"))
            })
    }) else {
        return;
    };
    let file = File::open(&path).unwrap();
    let dataset = "/BAND3_RADIANCE/STANDARD_MODE/OBSERVATIONS/radiance";
    let shape = file.dataset_info(dataset).unwrap().shape;
    assert!(file.axis_names(dataset).unwrap()[0].contains("time"));
    let slice = VolumeSlice::new(&shape, true, PinnedDefault::Middle);
    let volume = load_volume_data(&file, dataset, &shape, &slice, 100_000).unwrap();
    assert!(volume.sampled);
    assert!(volume.values.len() <= 100_000);
    assert_eq!(volume.values.len(), volume.specials.len());
    assert!(volume.color_range.is_some_and(|(low, high)| low < high));
    assert!(volume.dimensions.iter().all(|&length| length > 1));
}

#[cfg(test)]
#[test]
fn sampled_volume_chunks_planes_larger_than_reader_limit() {
    let directory = std::env::temp_dir().join(format!(
        "h5jive-volume-chunk-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("large_plane.hdf5");
    let file = hdf5_metno::File::create(&path).unwrap();
    let shape = [1, 2100, 2000];
    let values = (0..shape.iter().product::<usize>())
        .map(|index| index as f64)
        .collect::<Vec<_>>();
    file.new_dataset::<f64>()
        .shape(shape)
        .create("volume")
        .unwrap()
        .write_raw(&values)
        .unwrap();
    drop(file);

    let file = File::open(&path).unwrap();
    let slice = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    let volume = load_volume_data(&file, "/volume", &shape, &slice, 50_000).unwrap();
    let _ = std::fs::remove_dir_all(&directory);
    assert!(volume.sampled);
    assert!(volume.values.len() <= 50_000);
    assert_eq!(volume.values.len(), volume.specials.len());
    assert!(volume.color_range.is_some_and(|(low, high)| low < high));
    // Check every sampled voxel against its unique source index, across all
    // chunk boundaries, rather than only testing that allocation succeeded.
    let rows = axis_ticks(shape[1], volume.dimensions[1]);
    let columns = axis_ticks(shape[2], volume.dimensions[2]);
    let expected = rows
        .iter()
        .flat_map(|&row| {
            columns
                .iter()
                .map(move |&column| (row * shape[2] + column) as f32)
        })
        .collect::<Vec<_>>();
    assert_eq!(volume.values, expected);
    assert!(volume.specials.iter().all(|&special| special == 0));
}

#[test]
#[ignore = "manual validation with a 795 MB external GOME-2 product"]
fn exact_gome2_radiance_reads_all_voxels() {
    let path = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../mock_datasets/GOME2/01/15/20130115084607Z_32387_gome.nc"
    ));
    let file = File::open(path).unwrap();
    let shape = [1, 592, 32, 1024];
    let slice = VolumeSlice::new(&shape, true, PinnedDefault::Middle);
    let exact = load_exact_volume(
        &file,
        "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance",
        &shape,
        &slice,
    )
    .unwrap();
    assert_eq!(exact.values.len(), 592 * 32 * 1024);
    for [x, y, z] in [[0, 0, 0], [296, 16, 512], [591, 31, 1023]] {
        let source = file
            .region(
                "/MODE_NADIR/BAND_3/OBSERVATIONS/radiance",
                &[0, x, y, z],
                &[1, 1, 1, 1],
            )
            .unwrap();
        let index = x * exact.strides[0] + y * exact.strides[1] + z * exact.strides[2];
        assert_eq!(exact.values[index], source.data[0] as f32);
    }
}

#[test]
fn voxel_tooltip_hides_immediately_on_click_and_during_rotation_or_translation() {
    use dear_app::imgui::{Condition, Context};
    let mut context = Context::create();
    context.set_ini_filename(None::<String>).unwrap();
    context.io_mut().set_display_size([400.0, 300.0]);
    context.io_mut().set_delta_time(1.0 / 60.0);
    context
        .font_atlas()
        .try_claim_legacy_renderer()
        .unwrap()
        .build();
    let draw = |context: &mut Context, exporting: bool| {
        let ui = context.frame();
        let mut allowed = false;
        ui.window("Voxel hover")
            .position([0.0, 0.0], Condition::Always)
            .size([350.0, 250.0], Condition::Always)
            .build(|| {
                ui.set_cursor_screen_pos([20.0, 40.0]);
                ui.invisible_button_options(
                    "volume",
                    [200.0, 150.0],
                    InvisibleButtonOptions::new().mouse_buttons(
                        InvisibleButtonMouseButtons::LEFT
                            | InvisibleButtonMouseButtons::RIGHT
                            | InvisibleButtonMouseButtons::MIDDLE,
                    ),
                );
                allowed = volume_hover_is_idle(ui, ui.is_item_hovered(), exporting);
            });
        context.end_frame();
        allowed
    };
    draw(&mut context, false);
    context.io_mut().add_mouse_pos_event([80.0, 80.0]);
    assert!(draw(&mut context, false));
    assert!(!draw(&mut context, true));
    for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
        context.io_mut().add_mouse_button_event(button, true);
        assert!(
            !draw(&mut context, false),
            "a click hides the tooltip before dragging"
        );
        context.io_mut().add_mouse_pos_event([100.0, 100.0]);
        assert!(
            !draw(&mut context, false),
            "rotation and translation keep it hidden"
        );
        context.io_mut().add_mouse_button_event(button, false);
        assert!(draw(&mut context, false));
        context.io_mut().add_mouse_pos_event([80.0, 80.0]);
    }
    context.io_mut().add_mouse_pos_event([390.0, 290.0]);
    assert!(!draw(&mut context, false));
}

#[cfg(test)]
#[test]
fn rgb_volume_loader_uses_planar_layout_bounded_samples_and_cancellation() {
    use hdf5_metno::File as H5File;

    let path = std::env::temp_dir().join(format!(
        "h5jive-rgb-volume-loader-{}-{}.h5",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let shape = [3, 2, 2];
    let values = [
        0.0_f64,
        0.0,
        100.0,
        100.0, // source band 0 (blue)
        0.0,
        100.0,
        100.0,
        0.0, // source band 1 (green)
        f64::NAN,
        0.0,
        100.0,
        0.0, // source band 2 (red), first pixel missing
    ];
    {
        let writer = H5File::create(&path).unwrap();
        writer
            .new_dataset::<f64>()
            .shape(shape)
            .create("cube")
            .unwrap()
            .write_raw(&values)
            .unwrap();
    }
    let mut file = File::open(&path).unwrap();
    let derived = file
        .add_derived_view(h5jive_data::DerivedRecipe::rgb("/cube", [2, 1, 0]))
        .unwrap();
    assert_eq!(
        file.derived_semantics(&derived),
        Some(h5jive_data::DerivedSemantics::Rgb)
    );
    let slice = VolumeSlice::for_rgb(&shape);
    let rgb = VolumeRgbKey::new(
        RgbDisplayPreference {
            stretch: RgbStretchPreference::Fixed,
            lower_percentile: 2.0,
            upper_percentile: 98.0,
            fixed_lower: 0.0,
            fixed_upper: 100.0,
            transfer: RgbTransfer::Linear,
            gamma: 1.0,
        },
        [0.2, 0.4, 0.6, 1.0],
    );
    let limits = [(0.0, 100.0); 3];
    let exact = load_rgb_volume(
        &file,
        &derived,
        &shape,
        &slice,
        VolumeResolution::adaptive(100),
        &rgb,
        limits,
        &|| false,
    )
    .unwrap();
    assert_eq!(exact.dimensions, [2, 2, 1]);
    assert_eq!(exact.strides, [2, 1, 0]);
    assert!(exact.values.is_empty());
    assert!(exact.specials.is_empty());
    assert!(!exact.sampled);
    assert_eq!(
        exact.direct_colors,
        Some(vec![
            [51, 102, 153, 255],
            [0, 255, 0, 255],
            [255, 255, 255, 255],
            [0, 0, 255, 255],
        ])
    );
    let bounded = load_rgb_volume(
        &file,
        &derived,
        &shape,
        &slice,
        VolumeResolution::adaptive(2),
        &rgb,
        limits,
        &|| false,
    )
    .unwrap();
    assert_eq!(bounded.dimensions, [1, 2, 1]);
    assert!(bounded.sampled);
    assert_eq!(
        bounded.direct_colors,
        Some(vec![[255, 255, 255, 255], [0, 0, 255, 255]])
    );
    let generic = VolumeSlice::new(&shape, false, PinnedDefault::Start);
    assert!(load_rgb_volume(
        &file,
        &derived,
        &shape,
        &generic,
        VolumeResolution::adaptive(100),
        &rgb,
        limits,
        &|| false,
    )
    .is_err());
    assert!(load_rgb_volume(
        &file,
        &derived,
        &shape,
        &slice,
        VolumeResolution::adaptive(100),
        &rgb,
        limits,
        &|| true,
    )
    .is_err());
    drop(file);
    let _ = std::fs::remove_file(path);
}

#[cfg(test)]
#[test]
fn rgb_volume_selection_initializes_planar_slice_and_tooltip_reports_display_color() {
    use hdf5_metno::File as H5File;

    let path = std::env::temp_dir().join(format!(
        "h5jive-rgb-volume-selection-{}-{}.h5",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let shape = [3, 2, 2];
    {
        let writer = H5File::create(&path).unwrap();
        writer
            .new_dataset::<f64>()
            .shape(shape)
            .create("cube")
            .unwrap()
            .write_raw(&[0.0_f64; 12])
            .unwrap();
    }
    let mut file = File::open(&path).unwrap();
    let derived = file
        .add_derived_view(h5jive_data::DerivedRecipe::rgb("/cube", [2, 1, 0]))
        .unwrap();
    let selection = Selection {
        file: 0,
        path: derived,
    };
    let settings = Settings::for_screenshot("").unwrap();
    let mut app = App {
        session: SessionState::new(vec![file], &[(path.clone(), None)], Some(selection.clone())),
        workspace: WorkspaceState::new(&settings),
        dataset: DatasetState::new(),
        metadata: MetadataState::default(),
        pane: PaneState::new(&settings, ViewMode::Spatial3d),
        resource_monitor: ResourceMonitor::new(),
        gpu_initialized: Arc::new(AtomicBool::new(false)),
        wayland_session: false,
        forwarded_x11: false,
        display_backend: None,
        settings,
    };
    app.refresh_selected_view();
    let expected = VolumeSlice::for_rgb(&shape);
    assert_eq!(app.pane.volume.draft_slice, Some(expected.clone()));
    assert_eq!(app.pane.volume.applied_slice, Some(expected));
    let tooltip = app
        .volume_voxel_tooltip_text(
            &selection,
            &VolumeVoxelHit {
                coordinates: vec![0, 1, 0],
                sampled: false,
                rgb: Some([10, 20, 30]),
            },
        )
        .unwrap();
    assert!(tooltip.starts_with("RGB display color\n"));
    assert!(tooltip.contains("R 10, G 20, B 30"));
    assert!(tooltip.contains("X:"));
    assert!(tooltip.contains("Y:"));
    assert!(!tooltip.contains("Z:"));
    drop(app);
    let _ = std::fs::remove_file(path);
}

#[cfg(test)]
#[test]
fn rgb_composite_selection_switches_profiles_and_3d_to_slice() {
    use hdf5_metno::File as H5File;

    let path = std::env::temp_dir().join(format!(
        "h5jive-rgb-view-availability-{}-{}.h5",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let writer = H5File::create(&path).unwrap();
        writer
            .new_dataset::<f64>()
            .shape([3, 2, 2])
            .create("cube")
            .unwrap()
            .write_raw(&[0.0_f64; 12])
            .unwrap();
    }
    let mut file = File::open(&path).unwrap();
    let derived = file
        .add_derived_view(h5jive_data::DerivedRecipe::rgb("/cube", [2, 1, 0]))
        .unwrap();
    let selection = Selection {
        file: 0,
        path: derived,
    };
    let settings = Settings::for_screenshot("").unwrap();
    let mut app = App {
        session: SessionState::new(vec![file], &[(path.clone(), None)], Some(selection)),
        workspace: WorkspaceState::new(&settings),
        dataset: DatasetState::new(),
        metadata: MetadataState::default(),
        pane: PaneState::new(&settings, ViewMode::Spatial3d),
        resource_monitor: ResourceMonitor::new(),
        gpu_initialized: Arc::new(AtomicBool::new(false)),
        wayland_session: false,
        forwarded_x11: false,
        display_backend: None,
        settings,
    };
    assert!(app.selected_rgb_composite());
    app.refresh_selected_view();
    assert_eq!(app.pane.view, ViewMode::Slice2d);
    app.pane.view = ViewMode::Profiles1d;
    app.refresh_selected_view();
    assert_eq!(app.pane.view, ViewMode::Slice2d);
    assert!(!ViewMode::Spatial3d.available_for(true, true, true, true, true));
    assert!(!ViewMode::Profiles1d.available_for(true, true, true, true, true));
    assert!(ViewMode::Slice2d.available_for(true, true, true, true, true));
    drop(app);
    let _ = std::fs::remove_file(path);
}

#[test]
fn rgb_volume_keys_track_display_preferences_fill_and_resolution() {
    let slice = VolumeSlice::for_rgb(&[3, 2, 2]);
    let key = |resolution, rgb| VolumeKey {
        version: DatasetVersion::default(),
        file: 0,
        path: "/cube/@h5jive/rgb/2/1/0".into(),
        slice: slice.clone(),
        resolution,
        rgb: Some(rgb),
    };
    let fill = [0.2, 0.4, 0.6, 1.0];
    let preference = |lower_percentile: f64, gamma: f64| RgbDisplayPreference {
        stretch: RgbStretchPreference::SharedPercentile,
        lower_percentile,
        upper_percentile: 98.0,
        fixed_lower: 0.0,
        fixed_upper: 1.0,
        transfer: RgbTransfer::Gamma,
        gamma,
    };
    let base = key(
        VolumeResolution::adaptive(100),
        VolumeRgbKey::new(preference(2.0, 1.0), fill),
    );
    assert!(volume_keys_compatible(&base, &base));
    assert!(!volume_keys_compatible(
        &base,
        &key(
            VolumeResolution::adaptive(100),
            VolumeRgbKey::new(preference(5.0, 1.0), fill),
        )
    ));
    assert!(!volume_keys_compatible(
        &base,
        &key(
            VolumeResolution::adaptive(100),
            VolumeRgbKey::new(preference(2.0, 2.0), fill),
        )
    ));
    assert!(!volume_keys_compatible(
        &base,
        &key(
            VolumeResolution::adaptive(100),
            VolumeRgbKey::new(preference(2.0, 1.0), [0.1, 0.2, 0.3, 1.0]),
        )
    ));
    assert!(!volume_keys_compatible(
        &base,
        &key(
            VolumeResolution::adaptive(101),
            VolumeRgbKey::new(preference(2.0, 1.0), fill),
        )
    ));
}
