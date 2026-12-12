//! The apps the launcher knows.
//!
//! The list ships inside the launcher (`catalog.json` at the repository root) and is refreshed
//! from the same file on the launcher repository's `main` branch, so a new DraftCraft Engineering
//! Ventures app shows up without a launcher release.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::paths;

const EMBEDDED: &str = include_str!("../catalog.json");

/// The launcher's own GitHub repository (`owner/name`), for its self-update and for refreshing
/// this catalog. Not set yet: until it is, the built-in catalog is used and the launcher doesn't
/// update itself.
/// The website of DraftCraft Engineering Ventures and its apps.
pub const WEBSITE: &str = "https://draftcraft.dev";

pub const LAUNCHER_REPO: Option<&str> = Some("DraftCraft-DEV/DEV-Launcher");

/// Where the up-to-date catalog lives, once the launcher has a repository.
pub fn remote_url() -> Option<String> {
    LAUNCHER_REPO.map(|repo| format!("https://raw.githubusercontent.com/{repo}/main/catalog.json"))
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub schema: u32,
    pub apps: Vec<AppDef>,
}

/// Text in several languages; English is the fallback.
pub type Localized = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AppDef {
    pub id: String,
    pub name: String,
    /// GitHub `owner/name` that publishes the releases.
    pub repo: String,
    /// `#RRGGBB`.
    #[serde(default)]
    pub accent: Option<String>,
    /// Release files are `<asset_prefix>-<os>-<arch>.<ext>`.
    pub asset_prefix: String,
    #[serde(default)]
    pub tagline: Localized,
    #[serde(default)]
    pub description: Localized,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    /// A PNG icon to download for apps whose icon isn't built in.
    #[serde(default)]
    pub icon_url: Option<String>,
    /// Shown as "coming soon": listed, nothing to install yet.
    #[serde(default)]
    pub coming_soon: bool,
    #[serde(default)]
    pub macos: MacDef,
    #[serde(default)]
    pub windows: WinDef,
    #[serde(default)]
    pub linux: LinuxDef,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MacDef {
    pub bundle_id: String,
    /// `DraftCraft.app`
    pub app_name: String,
    /// Bundle ids the app had before `bundle_id` (DraftCraft was `dev.skryx.draftcraft` until
    /// 3.2.1). A copy carrying one is still this app: it is found, updated and quit like today's.
    #[serde(default)]
    pub old_bundle_ids: Vec<String>,
}

impl MacDef {
    /// Every bundle id the app is known by, today's first.
    pub fn bundle_ids(&self) -> Vec<&str> {
        std::iter::once(&self.bundle_id).chain(&self.old_bundle_ids).map(String::as_str).filter(|id| !id.is_empty()).collect()
    }

    /// Whether `id` (a bundle's `CFBundleIdentifier`) is one of [`Self::bundle_ids`].
    pub fn is_bundle_id(&self, id: Option<&str>) -> bool {
        id.is_some_and(|id| self.bundle_ids().contains(&id))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WinDef {
    /// The program in the portable zip (`DraftCraft.exe`).
    pub exe: String,
    /// The program the setup installs and registers under `App Paths` (`draftcraft.exe`).
    pub installed_exe: String,
    /// `DisplayName` of the Windows Installer product.
    pub display_name: String,
    /// The top folder inside the portable zip, dropped when unpacking.
    #[serde(default)]
    pub zip_root: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LinuxDef {
    /// Name of the .deb/.rpm/Arch package.
    pub package: String,
    /// The program a package puts on `PATH`.
    pub binary: String,
    /// Desktop entry id (`<id>.desktop`) and icon name.
    pub desktop_id: String,
    /// File name for the AppImage the launcher installs.
    pub appimage_name: String,
}

impl AppDef {
    pub fn tagline(&self, lang: &str) -> &str {
        pick(&self.tagline, lang)
    }

    pub fn description(&self, lang: &str) -> &str {
        pick(&self.description, lang)
    }

    pub fn accent_rgb(&self) -> Option<[u8; 3]> {
        parse_hex(self.accent.as_deref()?)
    }

    pub fn releases_url(&self) -> String {
        format!("https://github.com/{}/releases", self.repo)
    }

    /// Release downloads must come from here.
    pub fn download_prefix(&self) -> String {
        format!("https://github.com/{}/releases/download/", self.repo)
    }
}

fn pick<'a>(text: &'a Localized, lang: &str) -> &'a str {
    text.get(lang).or_else(|| text.get("en")).or_else(|| text.values().next()).map_or("", String::as_str)
}

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

impl Catalog {
    pub fn embedded() -> Self {
        serde_json::from_str(EMBEDDED).expect("the built-in catalog.json is valid")
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        let c: Self = serde_json::from_slice(bytes).ok()?;
        let valid = !c.apps.is_empty()
            && c.apps.iter().all(|a| {
                !a.id.is_empty()
                    && a.id.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
                    && a.repo.split('/').count() == 2
                    && !a.asset_prefix.is_empty()
            });
        valid.then_some(c)
    }

    fn cache_file() -> std::path::PathBuf {
        paths::cache_dir().join("catalog.json")
    }

    /// The last catalog downloaded, or the built-in one.
    pub fn load() -> Self {
        std::fs::read(Self::cache_file()).ok().and_then(|b| Self::parse(&b)).unwrap_or_else(Self::embedded)
    }

    /// Download the current catalog; `None` when offline or the file is not valid.
    pub fn fetch() -> Option<Self> {
        let url = remote_url()?;
        let bytes = crate::net::get_bytes(&url).map_err(|e| log::info!("catalog not refreshed: {e}")).ok()?;
        let catalog = Self::parse(&bytes)?;
        let _ = paths::write_atomic(&Self::cache_file(), &bytes);
        Some(catalog)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_catalog_is_valid() {
        let c = Catalog::parse(EMBEDDED.as_bytes()).expect("valid");
        let dc = c.apps.iter().find(|a| a.id == "draftcraft").expect("DraftCraft is listed");
        assert_eq!(dc.repo, "DraftCraft-DEV/DraftCraft");
        assert_eq!(dc.macos.bundle_id, "dev.draftcraft.draftcraft");
        assert_eq!(dc.macos.bundle_ids(), ["dev.draftcraft.draftcraft", "dev.skryx.draftcraft"]);
        assert_eq!(dc.linux.desktop_id, "dev.draftcraft.draftcraft");
        assert_eq!(dc.accent_rgb(), Some([0x3e, 0xa6, 0xe8]));
        assert!(!dc.tagline("it").is_empty() && dc.tagline("it") != dc.tagline("en"));
        assert_eq!(dc.tagline("fr"), dc.tagline("en"));
    }

    /// DraftCraft 3.2.1 changed its bundle id: a copy with the old one, or a disk image with the
    /// new one, is still DraftCraft. Another app's id is not, and an empty id matches nothing.
    #[test]
    fn an_app_is_known_by_its_old_bundle_ids_too() {
        let mac = MacDef {
            bundle_id: "dev.draftcraft.draftcraft".into(),
            app_name: "DraftCraft.app".into(),
            old_bundle_ids: vec!["dev.skryx.draftcraft".into()],
        };
        assert!(mac.is_bundle_id(Some("dev.draftcraft.draftcraft")));
        assert!(mac.is_bundle_id(Some("dev.skryx.draftcraft")));
        for other in ["dev.draftcraft.steelcraft", "ai.storyteller.cadcraft", "", "DEV.DRAFTCRAFT.DRAFTCRAFT"] {
            assert!(!mac.is_bundle_id(Some(other)), "{other}");
        }
        assert!(!mac.is_bundle_id(None));
        assert!(!MacDef::default().is_bundle_id(Some("")));
    }

    /// A catalog written before `old_bundle_ids` existed still reads.
    #[test]
    fn a_catalog_without_old_bundle_ids_reads() {
        let c = Catalog::parse(br#"{"apps":[{"id":"x","name":"X","repo":"a/b","asset_prefix":"x","macos":{"bundle_id":"a.b.x","app_name":"X.app"}}]}"#).expect("valid");
        assert_eq!(c.apps[0].macos.bundle_ids(), ["a.b.x"]);
    }

    #[test]
    fn a_bad_catalog_is_refused() {
        assert!(Catalog::parse(b"{\"apps\":[]}").is_none());
        assert!(Catalog::parse(b"{\"apps\":[{\"id\":\"../x\",\"name\":\"X\",\"repo\":\"a/b\",\"asset_prefix\":\"x\"}]}").is_none());
        assert!(Catalog::parse(b"not json").is_none());
    }
}
