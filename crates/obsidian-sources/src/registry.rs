use crate::addon::{parse_addon_configs, AddonProtocol, AddonSource, SourceConfig};
use crate::jiosaavn::{JioSaavnClient, JioSaavnSource};
use crate::monochrome::MonochromeSource;
use crate::types::{source_rank, MusicSource};
use crate::youtube::{YouTubeClient, YouTubeSource};
use obsidian_core::{Settings, SourceKind};
use std::sync::Arc;

pub const SOURCE_RANK: [SourceKind; 4] = [
    SourceKind::Addon,
    SourceKind::Monochrome,
    SourceKind::JioSaavn,
    SourceKind::YouTube,
];

pub fn is_monochrome_selected_anywhere(settings: &Settings) -> bool {
    settings.str("audio_quality_wifi") == "MONOCHROME_LOSSLESS"
        || settings.str("audio_quality_cellular") == "MONOCHROME_LOSSLESS"
        || settings.str("download_quality") == "MONOCHROME_LOSSLESS"
}

/// Descriptor for every configured source (including built-ins), in rank order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceDescriptor {
    pub id: String,
    pub kind: SourceKind,
    pub label: String,
    pub base_url: String,
    pub enabled: bool,
    pub allow_downloads: bool,
    pub check_valid_lossless: bool,
    pub supports_lossless: bool,
    pub supports_hi_res: bool,
    pub supports_dolby_atmos: bool,
    pub protocol: Option<AddonProtocol>,
}

pub fn build_all_configs(settings: &Settings) -> Vec<SourceDescriptor> {
    let addons = parse_addon_configs(settings);
    let mut out: Vec<SourceDescriptor> = addons
        .into_iter()
        .map(|c| SourceDescriptor {
            id: c.id,
            kind: SourceKind::Addon,
            label: c.label,
            base_url: c.base_url,
            enabled: c.enabled,
            allow_downloads: c.allow_downloads,
            check_valid_lossless: c.check_valid_lossless,
            supports_lossless: c.supports_lossless,
            supports_hi_res: c.supports_hi_res,
            supports_dolby_atmos: c.supports_dolby_atmos,
            protocol: None,
        })
        .collect();
    out.push(SourceDescriptor {
        id: "monochrome".to_string(),
        kind: SourceKind::Monochrome,
        label: "Native Lossless".to_string(),
        base_url: String::new(),
        enabled: is_monochrome_selected_anywhere(settings),
        allow_downloads: settings.str("download_quality") == "MONOCHROME_LOSSLESS",
        check_valid_lossless: true,
        supports_lossless: true,
        supports_hi_res: true,
        supports_dolby_atmos: true,
        protocol: None,
    });
    out.push(SourceDescriptor {
        id: "jiosaavn".to_string(),
        kind: SourceKind::JioSaavn,
        label: "JioSaavn".to_string(),
        base_url: String::new(),
        enabled: settings.bool("jiosaavn_enabled"),
        allow_downloads: true,
        check_valid_lossless: false,
        supports_lossless: false,
        supports_hi_res: false,
        supports_dolby_atmos: false,
        protocol: None,
    });
    out.push(SourceDescriptor {
        id: "youtube".to_string(),
        kind: SourceKind::YouTube,
        label: "YouTube Music".to_string(),
        base_url: String::new(),
        enabled: true,
        allow_downloads: true,
        check_valid_lossless: false,
        supports_lossless: false,
        supports_hi_res: false,
        supports_dolby_atmos: false,
        protocol: None,
    });
    out
}

/// Holds the shared YouTube client so its stream cache is reused across resolutions.
#[derive(Clone)]
pub struct SourceRegistry {
    pub youtube: Arc<YouTubeClient>,
    pub jiosaavn: Arc<JioSaavnClient>,
}

impl SourceRegistry {
    pub fn new(settings: &Settings) -> Self {
        Self {
            youtube: Arc::new(YouTubeClient::new(settings.ytdlp_path())),
            jiosaavn: Arc::new(JioSaavnClient::default()),
        }
    }

    pub fn with_clients(youtube: Arc<YouTubeClient>, jiosaavn: Arc<JioSaavnClient>) -> Self {
        Self { youtube, jiosaavn }
    }

    /// Active sources for playback in rank order.
    pub fn active_for_playback(&self, settings: &Settings) -> Vec<Arc<dyn MusicSource>> {
        let mut sources: Vec<Arc<dyn MusicSource>> = Vec::new();
        for cfg in build_all_configs(settings) {
            if !cfg.enabled {
                continue;
            }
            match cfg.kind {
                SourceKind::Addon => {
                    if !cfg.base_url.trim().is_empty() {
                        let config = SourceConfig {
                            id: cfg.id.clone(),
                            kind: SourceKind::Addon,
                            label: cfg.label.clone(),
                            base_url: cfg.base_url.clone(),
                            enabled: cfg.enabled,
                            allow_downloads: cfg.allow_downloads,
                            check_valid_lossless: cfg.check_valid_lossless,
                            supports_lossless: cfg.supports_lossless,
                            supports_hi_res: cfg.supports_hi_res,
                            supports_dolby_atmos: cfg.supports_dolby_atmos,
                            custom_headers: Default::default(),
                        };
                        sources.push(Arc::new(AddonSource::new(config)));
                    }
                }
                SourceKind::Monochrome => {
                    if settings.str("audio_quality_wifi") == "MONOCHROME_LOSSLESS" {
                        sources.push(Arc::new(MonochromeSource::new(settings.clone())));
                    }
                }
                SourceKind::JioSaavn => {
                    sources.push(Arc::new(JioSaavnSource::new(self.jiosaavn.clone())));
                }
                SourceKind::YouTube => {
                    sources.push(Arc::new(YouTubeSource::new(self.youtube.clone())));
                }
                SourceKind::Local | SourceKind::Downloaded => {}
            }
        }
        if !sources.iter().any(|s| s.kind() == SourceKind::YouTube) {
            sources.push(Arc::new(YouTubeSource::new(self.youtube.clone())));
        }
        sources
    }

    /// Active sources for downloads in rank order.
    pub fn active_for_downloads(&self, settings: &Settings) -> Vec<Arc<dyn MusicSource>> {
        let mut sources: Vec<Arc<dyn MusicSource>> = Vec::new();
        for cfg in build_all_configs(settings) {
            if !cfg.enabled {
                continue;
            }
            match cfg.kind {
                SourceKind::Addon => {
                    if !cfg.base_url.trim().is_empty() && cfg.allow_downloads {
                        let config = SourceConfig {
                            id: cfg.id.clone(),
                            kind: SourceKind::Addon,
                            label: cfg.label.clone(),
                            base_url: cfg.base_url.clone(),
                            enabled: cfg.enabled,
                            allow_downloads: cfg.allow_downloads,
                            check_valid_lossless: cfg.check_valid_lossless,
                            supports_lossless: cfg.supports_lossless,
                            supports_hi_res: cfg.supports_hi_res,
                            supports_dolby_atmos: cfg.supports_dolby_atmos,
                            custom_headers: Default::default(),
                        };
                        sources.push(Arc::new(AddonSource::new(config)));
                    }
                }
                SourceKind::Monochrome => {
                    if settings.str("download_quality") == "MONOCHROME_LOSSLESS" {
                        sources.push(Arc::new(MonochromeSource::new(settings.clone())));
                    }
                }
                SourceKind::JioSaavn => {
                    sources.push(Arc::new(JioSaavnSource::new(self.jiosaavn.clone())));
                }
                SourceKind::YouTube => {
                    sources.push(Arc::new(YouTubeSource::new(self.youtube.clone())));
                }
                SourceKind::Local | SourceKind::Downloaded => {}
            }
        }
        if !sources.iter().any(|s| s.kind() == SourceKind::YouTube) {
            sources.push(Arc::new(YouTubeSource::new(self.youtube.clone())));
        }
        sources
    }

    pub async fn health_for_descriptor(
        &self,
        settings: &Settings,
        cfg: &SourceDescriptor,
    ) -> crate::types::SourceHealthResult {
        match cfg.kind {
            SourceKind::Addon => {
                let config = SourceConfig {
                    id: cfg.id.clone(),
                    kind: SourceKind::Addon,
                    label: cfg.label.clone(),
                    base_url: cfg.base_url.clone(),
                    enabled: cfg.enabled,
                    allow_downloads: cfg.allow_downloads,
                    check_valid_lossless: cfg.check_valid_lossless,
                    supports_lossless: cfg.supports_lossless,
                    supports_hi_res: cfg.supports_hi_res,
                    supports_dolby_atmos: cfg.supports_dolby_atmos,
                    custom_headers: Default::default(),
                };
                AddonSource::new(config).health().await
            }
            SourceKind::Monochrome => MonochromeSource::new(settings.clone()).health().await,
            SourceKind::JioSaavn => JioSaavnSource::new(self.jiosaavn.clone()).health().await,
            SourceKind::YouTube => YouTubeSource::new(self.youtube.clone()).health().await,
            SourceKind::Local | SourceKind::Downloaded => {
                crate::types::SourceHealthResult::ok("Local files")
            }
        }
    }
}

/// Active source kinds for playback in rank order (useful for tests and UI).
pub fn active_playback_kinds(settings: &Settings) -> Vec<SourceKind> {
    let registry = SourceRegistry::new(settings);
    registry
        .active_for_playback(settings)
        .into_iter()
        .map(|s| s.kind())
        .collect()
}

/// Active source kinds for downloads in rank order.
pub fn active_download_kinds(settings: &Settings) -> Vec<SourceKind> {
    let registry = SourceRegistry::new(settings);
    registry
        .active_for_downloads(settings)
        .into_iter()
        .map(|s| s.kind())
        .collect()
}

pub fn rank_of(kind: SourceKind) -> u8 {
    source_rank(kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::addon::serialize_addon_configs;

    #[test]
    fn monochrome_selected_anywhere() {
        let settings = Settings::default();
        assert!(!is_monochrome_selected_anywhere(&settings));
        let mut s = settings.clone();
        s.set_str("audio_quality_wifi", "MONOCHROME_LOSSLESS")
            .unwrap();
        assert!(is_monochrome_selected_anywhere(&s));
        let mut s = settings.clone();
        s.set_str("download_quality", "MONOCHROME_LOSSLESS")
            .unwrap();
        assert!(is_monochrome_selected_anywhere(&s));
    }

    #[test]
    fn build_all_configs_orders_addons_then_builtins() {
        let config = SourceConfig {
            id: "a1".into(),
            kind: SourceKind::Addon,
            label: "A".into(),
            base_url: "https://a.example".into(),
            enabled: true,
            allow_downloads: true,
            check_valid_lossless: false,
            supports_lossless: true,
            supports_hi_res: false,
            supports_dolby_atmos: false,
            custom_headers: Default::default(),
        };
        let mut settings = Settings::default();
        settings
            .set_str("addon_sources_json", &serialize_addon_configs(&[config]))
            .unwrap();
        let kinds: Vec<SourceKind> = build_all_configs(&settings)
            .iter()
            .map(|c| c.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![
                SourceKind::Addon,
                SourceKind::Monochrome,
                SourceKind::JioSaavn,
                SourceKind::YouTube
            ]
        );
        // rep. of rank order
        assert_eq!(
            SOURCE_RANK,
            [
                SourceKind::Addon,
                SourceKind::Monochrome,
                SourceKind::JioSaavn,
                SourceKind::YouTube
            ]
        );
    }

    #[test]
    fn active_playback_lists_follow_settings() {
        let mut settings = Settings::default();
        assert_eq!(
            active_playback_kinds(&settings),
            vec![SourceKind::JioSaavn, SourceKind::YouTube]
        );
        settings.set_bool("jiosaavn_enabled", false).unwrap();
        assert_eq!(active_playback_kinds(&settings), vec![SourceKind::YouTube]);
        settings.set_bool("jiosaavn_enabled", true).unwrap();
        settings
            .set_str("audio_quality_wifi", "MONOCHROME_LOSSLESS")
            .unwrap();
        assert_eq!(
            active_playback_kinds(&settings),
            vec![
                SourceKind::Monochrome,
                SourceKind::JioSaavn,
                SourceKind::YouTube
            ]
        );
        settings
            .set_str("download_quality", "MONOCHROME_LOSSLESS")
            .unwrap();
        assert_eq!(
            active_download_kinds(&settings),
            vec![
                SourceKind::Monochrome,
                SourceKind::JioSaavn,
                SourceKind::YouTube
            ]
        );
    }

    #[test]
    fn downloads_exclude_addons_with_allow_downloads_false() {
        let config = SourceConfig {
            id: "a1".into(),
            kind: SourceKind::Addon,
            label: "A".into(),
            base_url: "https://a.example".into(),
            enabled: true,
            allow_downloads: false,
            check_valid_lossless: false,
            supports_lossless: true,
            supports_hi_res: false,
            supports_dolby_atmos: false,
            custom_headers: Default::default(),
        };
        let mut settings = Settings::default();
        settings
            .set_str("addon_sources_json", &serialize_addon_configs(&[config]))
            .unwrap();
        settings
            .set_str("audio_quality_wifi", "MONOCHROME_LOSSLESS")
            .unwrap();
        assert_eq!(
            active_playback_kinds(&settings),
            vec![
                SourceKind::Addon,
                SourceKind::Monochrome,
                SourceKind::JioSaavn,
                SourceKind::YouTube
            ]
        );
        settings
            .set_str("download_quality", "MONOCHROME_LOSSLESS")
            .unwrap();
        assert_eq!(
            active_download_kinds(&settings),
            vec![
                SourceKind::Monochrome,
                SourceKind::JioSaavn,
                SourceKind::YouTube
            ]
        );
    }
}
