// Copyright 2026 OpenC3, Inc.
// All Rights Reserved.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
// See LICENSE.md for more details.
//
// This file may also be used under the terms of a commercial license
// if purchased from OpenC3, Inc.

//! Persisted application settings (the COSMOS URL and the run-locally toggle),
//! stored as JSON under the app root so they survive between runs.

use crate::context::Context;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The default COSMOS web UI URL.
pub const DEFAULT_COSMOS_URL: &str = "http://localhost:2900";

/// Which edition of COSMOS to install and manage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edition {
    Core,
    Enterprise,
}

impl Edition {
    /// All editions, for the settings/setup selector.
    pub const ALL: [Edition; 2] = [Edition::Core, Edition::Enterprise];

    pub fn is_enterprise(self) -> bool {
        matches!(self, Edition::Enterprise)
    }
}

impl std::fmt::Display for Edition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Edition::Core => "COSMOS Core",
            Edition::Enterprise => "COSMOS Enterprise",
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
// Fill any missing field from `Default` so older/newer settings files stay
// readable as fields are added.
#[serde(default)]
pub struct Settings {
    /// The COSMOS web UI URL used by "Open COSMOS in Browser" (and the readiness
    /// probe when running locally).
    pub cosmos_url: String,
    /// Whether COSMOS runs locally, managed by this app via Docker. When false
    /// the app doesn't offer Docker/COSMOS installs or start/stop controls and
    /// simply opens the configured (remote) URL.
    pub run_locally: bool,
    /// Which COSMOS edition to install/manage.
    pub edition: Edition,
    /// Access token for the private COSMOS Enterprise repo (repos.openc3.com).
    /// Only used when `edition` is Enterprise.
    pub enterprise_token: String,
    /// Development mode: force OPENC3_TAG / OPENC3_ENTERPRISE_TAG to "latest"
    /// and drive COSMOS from a local source checkout's `openc3.sh`.
    pub dev_mode: bool,
    /// The local **core** source checkout used in development mode. Always the
    /// source of the openc3 Python library (`OPENC3_DEVEL`). For Core edition it
    /// also provides the `openc3.sh` COSMOS is run from.
    pub dev_folder: String,
    /// The local **enterprise** source checkout, used in development mode only
    /// when the edition is Enterprise. It provides the `openc3.sh`/compose COSMOS
    /// is run from; the Python library still comes from `dev_folder` (core).
    pub dev_folder_enterprise: String,
    /// A release version the user chose to skip; the update prompt won't reappear
    /// for it (a newer version still prompts). Empty = nothing skipped.
    pub skipped_version: String,
    /// A COSMOS version the user chose to skip (same semantics as
    /// `skipped_version`, but for the COSMOS-itself update prompt).
    pub cosmos_skipped_version: String,
    /// Explicit bridge preference. When absent (including settings files from
    /// older app versions), bridge support follows the installed COSMOS
    /// version: enabled for 7.4.0+, disabled for older/unknown versions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_bridge: Option<bool>,
    /// UI zoom factor (1.0 = 100%). Scales the GUI's rem size; see
    /// [`ZOOM_LEVELS`] for the steps ⌘+/⌘− move through.
    pub zoom: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cosmos_url: DEFAULT_COSMOS_URL.to_string(),
            run_locally: true,
            edition: Edition::Core,
            enterprise_token: String::new(),
            dev_mode: false,
            dev_folder: String::new(),
            dev_folder_enterprise: String::new(),
            skipped_version: String::new(),
            cosmos_skipped_version: String::new(),
            disable_bridge: None,
            zoom: 1.0,
        }
    }
}

impl Settings {
    fn path(ctx: &Context) -> PathBuf {
        ctx.paths.root.join("openc3-cosmos-app-settings.json")
    }

    /// Load settings from disk, falling back to defaults on any error.
    pub fn load(ctx: &Context) -> Self {
        let mut settings: Self = std::fs::read_to_string(Self::path(ctx))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        settings.zoom = clamp_zoom(settings.zoom);
        settings
    }

    /// Persist settings to disk (best effort; warns on failure).
    pub fn save(&self, ctx: &Context) {
        let path = Self::path(ctx);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&path, json) {
                    crate::logging::warn("openc3-cosmos-app", &format!("could not save settings: {e}"));
                }
            }
            Err(e) => {
                crate::logging::warn("openc3-cosmos-app", &format!("could not serialize settings: {e}"));
            }
        }
    }

    /// The COSMOS URL to actually use, substituting the default when the stored
    /// value is blank.
    pub fn effective_cosmos_url(&self) -> &str {
        let trimmed = self.cosmos_url.trim();
        if trimmed.is_empty() {
            DEFAULT_COSMOS_URL
        } else {
            trimmed
        }
    }

    /// Whether bridge functionality should run. An explicit setting wins;
    /// otherwise it is enabled only for COSMOS 7.4.0 or newer. Development mode
    /// represents the current source tree (`latest`), so it supports the bridge.
    ///
    /// Reads the COSMOS `.env` file, so call it off the UI thread; the GUI
    /// caches the installed version and uses [`Self::bridge_enabled_for`].
    pub fn bridge_enabled(&self, cosmos_env: &std::path::Path) -> bool {
        self.bridge_enabled_for(crate::update::installed_cosmos_version(cosmos_env).as_deref())
    }

    /// [`Self::bridge_enabled`] given an already-known installed COSMOS version
    /// (`None` when not installed / unknown). Pure — safe on the UI thread.
    pub fn bridge_enabled_for(&self, installed_cosmos: Option<&str>) -> bool {
        if let Some(disabled) = self.disable_bridge {
            return !disabled;
        }
        if self.dev_mode {
            return true;
        }
        installed_cosmos.is_some_and(|version| crate::update::is_at_least(version, "7.4.0"))
    }
}

/// The zoom steps ⌘+ / ⌘− move through (browser-style).
pub const ZOOM_LEVELS: [f32; 9] = [0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0];
const ZOOM_EPSILON: f32 = 0.001;

/// Keep a (possibly hand-edited) zoom within the supported range.
pub fn clamp_zoom(zoom: f32) -> f32 {
    if !zoom.is_finite() {
        return 1.0;
    }
    zoom.clamp(ZOOM_LEVELS[0], ZOOM_LEVELS[ZOOM_LEVELS.len() - 1])
}

/// The next zoom step above `zoom` (stays at the maximum).
pub fn zoom_in(zoom: f32) -> f32 {
    ZOOM_LEVELS
        .iter()
        .copied()
        .find(|&level| level > zoom + ZOOM_EPSILON)
        .unwrap_or(ZOOM_LEVELS[ZOOM_LEVELS.len() - 1])
}

/// The next zoom step below `zoom` (stays at the minimum).
pub fn zoom_out(zoom: f32) -> f32 {
    ZOOM_LEVELS
        .iter()
        .rev()
        .copied()
        .find(|&level| level < zoom - ZOOM_EPSILON)
        .unwrap_or(ZOOM_LEVELS[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps() {
        assert_eq!(zoom_in(1.0), 1.1);
        assert_eq!(zoom_out(1.0), 0.9);
        assert_eq!(zoom_in(2.0), 2.0);
        assert_eq!(zoom_out(0.75), 0.75);
        // An off-step value snaps to the neighbouring step.
        assert_eq!(zoom_in(1.3), 1.5);
        assert_eq!(zoom_out(1.3), 1.25);
    }

    #[test]
    fn zoom_clamped() {
        assert_eq!(clamp_zoom(5.0), 2.0);
        assert_eq!(clamp_zoom(0.1), 0.75);
        assert_eq!(clamp_zoom(f32::NAN), 1.0);
        assert_eq!(clamp_zoom(1.25), 1.25);
    }

    #[test]
    fn zoom_defaults_when_missing() {
        let s: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(s.zoom, 1.0);
    }

    #[test]
    fn explicit_bridge_preference_wins_without_an_installed_version() {
        let missing_env = std::path::Path::new("this-file-does-not-exist");
        let mut settings = Settings::default();
        assert!(!settings.bridge_enabled(missing_env));

        settings.disable_bridge = Some(false);
        assert!(settings.bridge_enabled(missing_env));

        settings.disable_bridge = Some(true);
        assert!(!settings.bridge_enabled(missing_env));
    }

    #[test]
    fn development_mode_enables_bridge_by_default() {
        let settings = Settings {
            dev_mode: true,
            ..Settings::default()
        };
        assert!(settings.bridge_enabled(std::path::Path::new("this-file-does-not-exist")));
    }
}
