// The prototype's US 20m overlay. Offsets are kHz above 14 MHz.
// Keep the same intervals for the marker warning and the segment colors.
const SEGMENTS: [(f32, f32); 5] = [
    (0.0, 25.0),
    (25.0, 150.0),
    (150.0, 175.0),
    (175.0, 225.0),
    (225.0, 350.0),
];

pub struct Privileges {
    pub segments: [bool; 5],
    pub allowed: bool,
    pub description: &'static str,
}

pub fn privileges(license: i32, mode: i32, tuning: f32) -> Privileges {
    let available = (2..=4).contains(&license) && (0..=2).contains(&mode);
    let segments = [
        available && mode != 0 && license == 4,
        available && mode != 0,
        available && mode != 2 && license == 4,
        available && mode != 2 && license >= 3,
        available && mode != 2,
    ];
    let allowed = SEGMENTS
        .iter()
        .zip(segments)
        .any(|(&(start, end), enabled)| enabled && tuning >= start && tuning < end);
    let description = if !available {
        "No 20m access for this license"
    } else if allowed {
        "OK"
    } else {
        "Outside this license's limits"
    };
    Privileges {
        segments,
        allowed,
        description,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_segment_boundaries_match_license_and_mode() {
        // Expected permitted intervals for General, Advanced, Extra in USB, CW, Data order.
        type Case = (i32, i32, &'static [(f32, f32)]);
        let cases: [Case; 9] = [
            (2, 0, &[(225.0, 350.0)]),
            (2, 1, &[(25.0, 150.0), (225.0, 350.0)]),
            (2, 2, &[(25.0, 150.0)]),
            (3, 0, &[(175.0, 350.0)]),
            (3, 1, &[(25.0, 150.0), (175.0, 350.0)]),
            (3, 2, &[(25.0, 150.0)]),
            (4, 0, &[(150.0, 350.0)]),
            (4, 1, &[(0.0, 350.0)]),
            (4, 2, &[(0.0, 150.0)]),
        ];
        for (license, mode, ranges) in cases {
            for boundary in [0.0, 25.0, 150.0, 175.0, 225.0, 350.0] {
                for frequency in [boundary - 0.001, boundary, boundary + 0.001] {
                    let expected = ranges
                        .iter()
                        .any(|&(start, end)| frequency >= start && frequency < end);
                    assert_eq!(
                        privileges(license, mode, frequency).allowed,
                        expected,
                        "license {license}, mode {mode}, offset {frequency}"
                    );
                }
            }
        }
    }

    #[test]
    fn unavailable_licenses_and_invalid_inputs_never_allow_tuning() {
        for license in [-1, 0, 1, 5] {
            let state = privileges(license, 1, 100.0);
            assert!(!state.allowed);
            assert_eq!(state.segments, [false; 5]);
        }
        assert!(!privileges(4, 3, 100.0).allowed);
        assert!(!privileges(4, 1, f32::NAN).allowed);
    }
}
