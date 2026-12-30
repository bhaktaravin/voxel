//! The time of day, and what it does to the sky and the light.

use std::f32::consts::TAU;

use glam::Vec3;

use crate::terrain::smoothstep;

/// Seconds from one sunrise to the next.
pub const DAY_LENGTH: f32 = 600.0;

/// How far the sun's path leans to the south, so it never passes straight overhead.
const TILT: f32 = 0.35;

/// Colour of the sky around a rising or setting sun.
pub const GLOW: Vec3 = Vec3::new(1.0, 0.36, 0.10);

/// What the sky looks like at some moment. Colours are linear RGB.
#[derive(Clone, Copy, Debug)]
pub struct Sky {
    /// Direction of the sun. The moon is always on the opposite side.
    pub sun: Vec3,
    /// Multiplies the colour of everything in the world.
    pub light: Vec3,
    pub zenith: Vec3,
    pub horizon: Vec3,
    /// How strongly the sky around the sun turns to `GLOW`, for sunrises and sunsets.
    pub glow_strength: f32,
    /// Brightness of the stars, from 0 to 1.
    pub stars: f32,
}

impl Sky {
    /// `seconds` since a sunrise. May be negative, and may span several days.
    pub fn at(seconds: f32) -> Self {
        let angle = (seconds / DAY_LENGTH).rem_euclid(1.0) * TAU;
        // Rises in the east (+x) and sets in the west.
        let sun = Vec3::new(angle.cos(), angle.sin(), TILT).normalize();
        let day = smoothstep(-0.15, 0.3, sun.y);
        // Strongest with the sun right on the horizon.
        let twilight = (-(sun.y / 0.2).powi(2)).exp();

        let warmth = Vec3::ONE.lerp(Vec3::new(1.0, 0.72, 0.5), twilight * 0.7);
        Self {
            sun,
            light: Vec3::new(0.16, 0.20, 0.34).lerp(Vec3::ONE, day) * warmth,
            zenith: Vec3::new(0.002, 0.004, 0.015).lerp(Vec3::new(0.16, 0.36, 0.85), day),
            horizon: Vec3::new(0.010, 0.016, 0.045).lerp(Vec3::new(0.50, 0.69, 1.0), day),
            glow_strength: twilight * 0.9,
            stars: 1.0 - smoothstep(-0.25, 0.0, sun.y),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noon_is_bright_and_midnight_is_dark() {
        let noon = Sky::at(DAY_LENGTH * 0.25);
        let midnight = Sky::at(DAY_LENGTH * 0.75);
        assert!(noon.sun.y > 0.9 && midnight.sun.y < -0.5);
        assert!(noon.light.min_element() > 0.95 && noon.stars == 0.0);
        assert!(midnight.light.max_element() < 0.4 && midnight.stars == 1.0);
        // Still enough light to see by.
        assert!(midnight.light.min_element() > 0.1);
    }

    #[test]
    fn the_sky_changes_smoothly_and_repeats_every_day() {
        let step = 0.5;
        for i in -100..(2.0 * DAY_LENGTH / step) as i32 {
            let (now, next) = (Sky::at(i as f32 * step), Sky::at((i + 1) as f32 * step));
            for (a, b) in [
                (now.sun, next.sun),
                (now.light, next.light),
                (now.zenith, next.zenith),
                (now.horizon, next.horizon),
                (Vec3::splat(now.glow_strength), Vec3::splat(next.glow_strength)),
            ] {
                assert!(a.distance(b) < 0.04, "jump at {}", i as f32 * step);
            }
            let tomorrow = Sky::at(i as f32 * step + DAY_LENGTH);
            assert!(now.light.distance(tomorrow.light) < 0.001);
        }
    }
}
