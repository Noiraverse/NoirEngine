//! Trigonometry that gives the same bits on every OS and CPU.
//!
//! `f32::sin` and friends call the platform's math library, which rounds
//! differently on Windows, Linux and macOS, so a replay recorded on one
//! drifts on another. Simulation code (systems, physics, games) uses these
//! instead; drawing code can keep the `f32` methods.
//!
//! ```
//! use noir_core::math;
//! assert_eq!(math::sin(0.0), 0.0);
//! assert_eq!(math::hypot(3.0, 4.0), 5.0);
//! ```

/// Sine of `x` radians.
pub fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

/// Cosine of `x` radians.
pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
}

/// Angle of the point `(x, y)` from the +x axis, in radians, like `y.atan2(x)`.
pub fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}

/// Length of `(x, y)`, like `x.hypot(y)`.
pub fn hypot(x: f32, y: f32) -> f32 {
    libm::hypotf(x, y)
}
