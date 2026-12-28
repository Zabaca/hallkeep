use super::*;
use serde_json::Value;

/// The same cases that the console's test reads.
const CASES: &str = include_str!("../../cases/accent.json");

#[test]
fn a_colour_gets_the_shades_and_is_refused_as_in_the_console() {
    let cases: Vec<Value> = serde_json::from_str(CASES).unwrap();
    assert!(cases.len() > 250, "{}", cases.len());
    for case in cases {
        let colour = case["colour"].as_str().unwrap();
        match accent_for(colour) {
            Ok(shades) => {
                let is = serde_json::json!({
                    "--accent": shades.accent.to_string(),
                    "--accent-hover": shades.accent_hover.to_string(),
                    "--on-accent": shades.on_accent.to_string(),
                    "--on-accent-soft": shades.on_accent_soft.to_string(),
                    "--in-accent": shades.in_accent.to_string(),
                });
                assert_eq!(is, case["shades"], "{colour:?}");
            }
            Err(refused) => assert_eq!(case["refused"], refused.code(), "{colour:?}"),
        }
    }
}

#[test]
fn what_is_too_long_to_be_a_colour_is_not_read() {
    let long = format!("rgb({} 0 0)", "0".repeat(LONGEST));
    assert_eq!(accent_for(&long), Err(Refused::NotRead));
}

fn rgb(colour: Colour) -> Rgb {
    colour.0.map(|c| f64::from(c) / 255.0)
}

fn every_pair_reads(shades: &Shades) -> bool {
    [
        (shades.accent, shades.on_accent),
        (shades.accent, shades.on_accent_soft),
        (shades.accent_hover, shades.on_accent),
        (shades.on_accent, shades.in_accent),
    ]
    .iter()
    .all(|&(under, over)| contrast(rgb(under), rgb(over)) >= READABLE)
}

/// Every fifth level of each channel, and both ends: 140,608 colours. All 16,777,216 were tried once by
/// hand when this was written.
#[test]
fn text_on_a_colour_can_always_be_read() {
    let levels = (0..=255_u8).step_by(5);
    for r in levels.clone() {
        for g in levels.clone() {
            for b in levels.clone() {
                let colour = Colour([r, g, b]).to_string();
                let shades = accent_for(&colour).unwrap();
                assert!(every_pair_reads(&shades), "{colour}: {shades:?}");
                assert_eq!(shades.accent.to_string(), colour);
            }
        }
    }
}

proptest::proptest! {
    #[test]
    fn nothing_typed_as_a_colour_does_harm(typed in "(#|rgb\\(|hsl\\(|oklch\\()?[-+0-9a-f.%deg ,/]{0,40}\\)?") {
        if let Ok(shades) = accent_for(&typed) {
            assert!(every_pair_reads(&shades), "{typed:?}: {shades:?}");
        }
    }
}
