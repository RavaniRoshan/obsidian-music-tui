use crate::mpv::{spawn_mpv, AudioError, MpvHandle, MpvOptions};
use obsidian_core::Settings;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrossfadePlan {
    pub duration_ms: u64,
    pub equal_power: bool,
    pub steps: u32,
}

/// Plans the transition from persisted settings: AutoMix uses the equal-power curve and its
/// transition time; plain crossfade uses linear volume ramps.
pub fn crossfade_plan(settings: &Settings) -> CrossfadePlan {
    let automix = settings.bool("automix_enabled");
    let crossfade = settings.bool("crossfade_enabled");
    if !automix && !crossfade {
        return CrossfadePlan {
            duration_ms: 0,
            equal_power: false,
            steps: 0,
        };
    }
    let secs = if automix {
        settings.f64("automix_transition_time").clamp(1.0, 15.0)
    } else {
        settings.crossfade_duration_secs()
    };
    let duration_ms = (secs * 1000.0).round() as u64;
    let steps = (duration_ms / 50).clamp(1, 100) as u32;
    CrossfadePlan {
        duration_ms,
        equal_power: automix,
        steps,
    }
}

/// Returns `(outgoing, incoming)` gains at `progress` (0.0..=1.0).
pub fn crossfade_gains(progress: f64, equal_power: bool) -> (f64, f64) {
    let p = progress.clamp(0.0, 1.0);
    if equal_power {
        use std::f64::consts::FRAC_PI_2;
        ((p * FRAC_PI_2).cos(), (p * FRAC_PI_2).sin())
    } else {
        (1.0 - p, p)
    }
}

/// Volume pairs (outgoing, incoming) for each ramp step, ending at `target_volume`.
pub fn crossfade_volume_steps(
    active_start_volume: u8,
    target_volume: u8,
    steps: u32,
    equal_power: bool,
) -> Vec<(u8, u8)> {
    if steps == 0 {
        return vec![(active_start_volume, target_volume)];
    }
    (1..=steps)
        .map(|step| {
            let p = step as f64 / steps as f64;
            let (out_gain, in_gain) = crossfade_gains(p, equal_power);
            let out_v = (active_start_volume as f64 * out_gain).round() as u8;
            let in_v = (target_volume as f64 * in_gain).round() as u8;
            (out_v, in_v)
        })
        .collect()
}

/// Ramps the active mpv volume down and the standby mpv volume up over `duration_ms`.
pub async fn run_crossfade(
    active: &MpvHandle,
    standby: &MpvHandle,
    duration_ms: u64,
    equal_power: bool,
    active_start_volume: u8,
    target_volume: u8,
    steps: u32,
) {
    let steps = steps.max(1);
    let step_delay = Duration::from_millis((duration_ms / steps as u64).max(1));
    standby.set_pause(false);
    for (out_v, in_v) in
        crossfade_volume_steps(active_start_volume, target_volume, steps, equal_power)
    {
        active.set_volume(out_v);
        standby.set_volume(in_v);
        tokio::time::sleep(step_delay).await;
    }
    active.set_volume(0);
    standby.set_volume(target_volume);
}

/// Two mpv instances used to crossfade between tracks (spec §8.2).
/// The standby instance is spawned paused and preloads the next track.
pub struct DualPlayer {
    pub active: MpvHandle,
    pub standby: MpvHandle,
    pub active_volume: u8,
}

impl DualPlayer {
    pub async fn spawn(options: MpvOptions) -> Result<Self, AudioError> {
        let active = spawn_mpv(options.clone()).await?;
        let standby = spawn_mpv(options).await?;
        standby.set_pause(true);
        standby.set_volume(0);
        Ok(Self {
            active,
            standby,
            active_volume: 70,
        })
    }

    pub fn preload(&self, path: &Path) {
        self.standby.load(path);
    }

    /// Fades `active` out and `standby` in, then swaps the two instances.
    pub async fn crossfade(
        &mut self,
        duration_ms: u64,
        equal_power: bool,
        target_volume: u8,
    ) -> Result<(), AudioError> {
        run_crossfade(
            &self.active,
            &self.standby,
            duration_ms,
            equal_power,
            self.active_volume,
            target_volume,
            20,
        )
        .await;
        std::mem::swap(&mut self.active, &mut self.standby);
        self.active_volume = target_volume;
        self.standby.set_pause(true);
        self.standby.set_volume(0);
        Ok(())
    }

    pub fn quit(&self) {
        self.active.quit();
        self.standby.quit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_uses_crossfade_or_automix_settings() {
        let mut settings = Settings::default();
        settings.set_bool("crossfade_enabled", true).unwrap();
        settings.set_i64("crossfade_duration", 5).unwrap();
        settings.set_bool("automix_enabled", false).unwrap();
        let plan = crossfade_plan(&settings);
        assert_eq!(plan.duration_ms, 5000);
        assert!(!plan.equal_power);
        assert_eq!(plan.steps, 100);

        settings.set_bool("automix_enabled", true).unwrap();
        settings.set_i64("automix_transition_time", 3).unwrap();
        let plan = crossfade_plan(&settings);
        assert_eq!(plan.duration_ms, 3000);
        assert!(plan.equal_power);
        assert_eq!(plan.steps, 60);

        settings.set_bool("automix_enabled", false).unwrap();
        settings.set_bool("crossfade_enabled", false).unwrap();
        let plan = crossfade_plan(&settings);
        assert_eq!(plan.duration_ms, 0);
    }

    #[test]
    fn gains_linear_and_equal_power() {
        assert_eq!(crossfade_gains(0.0, false), (1.0, 0.0));
        assert_eq!(crossfade_gains(0.5, false), (0.5, 0.5));
        assert_eq!(crossfade_gains(1.0, false), (0.0, 1.0));
        let (out, inc) = crossfade_gains(0.5, true);
        assert!((out - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-9);
        assert!((inc - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-9);
        // constant power
        for i in 0..=10 {
            let (o, n) = crossfade_gains(i as f64 / 10.0, true);
            assert!((o * o + n * n - 1.0).abs() < 1e-9);
        }
    }

    #[test]
    fn volume_steps_ramp_from_active_to_target() {
        let steps = crossfade_volume_steps(80, 60, 4, false);
        assert_eq!(steps.len(), 4);
        assert_eq!(steps[0], (60, 15));
        assert_eq!(steps[3], (0, 60));
        let eq = crossfade_volume_steps(80, 60, 100, true);
        assert_eq!(eq.last().copied(), Some((0, 60)));
    }
}
