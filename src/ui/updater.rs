use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use flate2::read::GzDecoder;

use crate::APP_VERSION;
use crate::ui::settings::{extract_str_field, find_json_value_slice, parse_json_string_at};
use crate::ui::theme::WordTheme;

pub const GITHUB_OWNER: &str = "abdullahgharib";
pub const GITHUB_REPO: &str = "markdown-studio";
pub const RELEASES_LATEST_URL: &str =
    "https://api.github.com/repos/abdullahgharib/markdown-studio/releases/latest";
pub const CHANGELOG_RAW_URL: &str =
    "https://raw.githubusercontent.com/abdullahgharib/markdown-studio/main/changelog.md";
pub const RELEASES_PAGE_URL: &str =
    "https://github.com/abdullahgharib/markdown-studio/releases/latest";

const MAX_RELEASE_JSON_BYTES: u64 = 2 * 1024 * 1024;
const MAX_CHANGELOG_BYTES: u64 = 1024 * 1024;
const MAX_UPDATE_BINARY_BYTES: u64 = 150 * 1024 * 1024;

const TRUSTED_GITHUB_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
    pub sha256_hex: Option<String>,
    pub checksum_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub title: String,
    pub body: String,
    pub html_url: String,
    pub published_at: String,
    pub asset: Option<ReleaseAsset>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Checking { silent: bool },
    UpToDate { checked_version: String },
    Available(ReleaseInfo),
    Downloading {
        info: ReleaseInfo,
        downloaded: u64,
        total: u64,
    },
    ReadyToInstall {
        info: ReleaseInfo,
        staged_path: PathBuf,
    },
    Error {
        message: String,
        open_releases_fallback: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateModalAction {
    None,
    DownloadAndInstall,
    InstallAndRestart,
    SkipVersion(String),
    OpenReleasePage(String),
}

enum UpdateEvent {
    CheckFinished {
        silent: bool,
        result: Result<CheckOutcome, String>,
    },
    DownloadProgress {
        info: ReleaseInfo,
        downloaded: u64,
        total: u64,
    },
    DownloadFinished {
        info: ReleaseInfo,
        result: Result<PathBuf, DownloadErr>,
    },
}

enum CheckOutcome {
    UpToDate(String),
    Available(Box<ReleaseInfo>),
}

struct DownloadErr {
    message: String,
    open_releases_fallback: bool,
}

/// Manages background GitHub update checks, release notes display, downloads, and modal state.
pub struct UpdateManager {
    pub status: UpdateStatus,
    pub modal_open: bool,
    pub auto_install_on_download: bool,
    rx: Option<Receiver<UpdateEvent>>,
}

impl Default for UpdateManager {
    fn default() -> Self {
        Self {
            status: UpdateStatus::Idle,
            modal_open: false,
            auto_install_on_download: false,
            rx: None,
        }
    }
}

impl UpdateManager {
    pub fn is_busy(&self) -> bool {
        matches!(
            self.status,
            UpdateStatus::Checking { .. } | UpdateStatus::Downloading { .. }
        )
    }

    pub fn available_info(&self) -> Option<&ReleaseInfo> {
        match &self.status {
            UpdateStatus::Available(info)
            | UpdateStatus::Downloading { info, .. }
            | UpdateStatus::ReadyToInstall { info, .. } => Some(info),
            _ => None,
        }
    }

    /// Returns the newer version string to show in the top-bar badge unless it was skipped.
    pub fn visible_badge_version(&self, skipped_version: Option<&str>) -> Option<&str> {
        let info = self.available_info()?;
        if let Some(skipped) = skipped_version
            && normalize_version_str(skipped) == normalize_version_str(&info.version)
        {
            return None;
        }
        Some(info.version.as_str())
    }

    /// Starts an asynchronous GitHub Releases check.
    pub fn start_check(&mut self, ctx: &egui::Context, silent: bool) {
        if self.is_busy() {
            return;
        }
        self.status = UpdateStatus::Checking { silent };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = fetch_latest_release_checked();
            let _ = tx.send(UpdateEvent::CheckFinished { silent, result });
            repaint_ctx.request_repaint();
        });
    }

    /// Starts an asynchronous binary download for the currently available release.
    pub fn start_download(&mut self, ctx: &egui::Context) {
        let info = match &self.status {
            UpdateStatus::Available(info) => info.clone(),
            UpdateStatus::ReadyToInstall { .. } => return,
            _ => return,
        };
        let Some(asset) = info.asset.clone() else {
            let url = if info.html_url.is_empty() {
                RELEASES_PAGE_URL.to_string()
            } else {
                info.html_url.clone()
            };
            self.status = UpdateStatus::Error {
                message: format!(
                    "No compatible {} release asset found for v{}. Please download manually from GitHub Releases.",
                    std::env::consts::OS,
                    info.version
                ),
                open_releases_fallback: true,
            };
            let _ = url;
            return;
        };

        let dest_dir = match current_exe_dir() {
            Ok(d) => d,
            Err(err) => {
                self.status = UpdateStatus::Error {
                    message: err,
                    open_releases_fallback: true,
                };
                return;
            }
        };

        let total = asset.size;
        self.auto_install_on_download = true;
        self.status = UpdateStatus::Downloading {
            info: info.clone(),
            downloaded: 0,
            total,
        };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let tx_prog = tx.clone();
            let info_prog = info.clone();
            let ctx_prog = repaint_ctx.clone();
            let result = download_update_to_temp(&asset, &dest_dir, |downloaded, total_bytes| {
                let _ = tx_prog.send(UpdateEvent::DownloadProgress {
                    info: info_prog.clone(),
                    downloaded,
                    total: total_bytes,
                });
                ctx_prog.request_repaint();
            });
            let _ = tx.send(UpdateEvent::DownloadFinished { info, result });
            repaint_ctx.request_repaint();
        });
    }

    /// Polls background check/download events and returns `(status_msg, ready_to_auto_install)`.
    pub fn poll(&mut self) -> (Option<String>, bool) {
        let mut status_msg = None;
        let mut trigger_install = false;
        let Some(rx) = self.rx.take() else {
            return (None, false);
        };
        let mut keep_rx = true;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                UpdateEvent::CheckFinished { silent, result } => {
                    keep_rx = false;
                    match result {
                        Ok(CheckOutcome::UpToDate(ver)) => {
                            self.status = UpdateStatus::UpToDate {
                                checked_version: ver,
                            };
                            if !silent {
                                status_msg = Some(format!(
                                    "You're up to date (v{APP_VERSION})"
                                ));
                            }
                        }
                        Ok(CheckOutcome::Available(info)) => {
                            let info = *info;
                            let ver = info.version.clone();
                            self.status = UpdateStatus::Available(info);
                            if !silent {
                                status_msg = Some(format!("Update v{ver} is available!"));
                            }
                        }
                        Err(err) => {
                            if silent {
                                self.status = UpdateStatus::Idle;
                            } else {
                                self.status = UpdateStatus::Error {
                                    message: err,
                                    open_releases_fallback: true,
                                };
                            }
                        }
                    }
                }
                UpdateEvent::DownloadProgress {
                    info,
                    downloaded,
                    total,
                } => {
                    self.status = UpdateStatus::Downloading {
                        info,
                        downloaded,
                        total,
                    };
                }
                UpdateEvent::DownloadFinished { info, result } => {
                    keep_rx = false;
                    match result {
                        Ok(staged_path) => {
                            let ver = info.version.clone();
                            self.status = UpdateStatus::ReadyToInstall { info, staged_path };
                            status_msg = Some(format!("Downloaded Markdown Studio v{ver}"));
                            if self.auto_install_on_download {
                                self.auto_install_on_download = false;
                                trigger_install = true;
                            }
                        }
                        Err(err) => {
                            self.auto_install_on_download = false;
                            self.status = UpdateStatus::Error {
                                message: err.message,
                                open_releases_fallback: err.open_releases_fallback,
                            };
                        }
                    }
                }
            }
        }
        if keep_rx {
            self.rx = Some(rx);
        }
        (status_msg, trigger_install)
    }

    /// Renders the dedicated Update Available / What's Changed modal window.
    pub fn show_modal(
        &mut self,
        ctx: &egui::Context,
        theme: &WordTheme,
        skipped_version: Option<&str>,
    ) -> UpdateModalAction {
        let mut action = UpdateModalAction::None;
        if !self.modal_open {
            return action;
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            self.modal_open = false;
            return action;
        }

        let mut keep_open = true;
        egui::Window::new("Software Update")
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(540.0)
            .show(ctx, |ui| match self.status.clone() {
                UpdateStatus::Idle | UpdateStatus::Checking { .. } => {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new("Checking GitHub Releases for updates...")
                                .size(13.5)
                                .color(theme.text_primary),
                        );
                    });
                    ui.add_space(10.0);
                }
                UpdateStatus::UpToDate { checked_version } => {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "You're running the latest version (v{APP_VERSION})."
                        ))
                        .strong()
                        .size(14.0)
                        .color(theme.text_primary),
                    );
                    if !checked_version.is_empty() {
                        ui.label(
                            RichText::new(format!("Latest GitHub release: v{checked_version}"))
                                .size(12.0)
                                .color(theme.text_muted),
                        );
                    }
                    ui.add_space(10.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.modal_open = false;
                        }
                    });
                }
                UpdateStatus::Available(info) => {
                    render_release_header(ui, &info, theme);
                    render_release_notes_box(ui, &info.body, theme, 260.0);
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    let already_skipped = skipped_version.is_some_and(|s| {
                        normalize_version_str(s) == normalize_version_str(&info.version)
                    });
                    ui.horizontal(|ui| {
                        let primary_btn = egui::Button::new(
                            RichText::new(if info.asset.is_some() {
                                "Download & Install Update"
                            } else {
                                "Open Release Page"
                            })
                            .strong()
                            .color(Color32::WHITE),
                        )
                        .fill(theme.accent)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(6));
                        if ui.add(primary_btn).clicked() {
                            if info.asset.is_some() {
                                action = UpdateModalAction::DownloadAndInstall;
                            } else {
                                let url = if info.html_url.is_empty() {
                                    RELEASES_PAGE_URL.to_string()
                                } else {
                                    info.html_url.clone()
                                };
                                action = UpdateModalAction::OpenReleasePage(url);
                            }
                        }

                        if !already_skipped && ui.button("Skip This Version").clicked() {
                            action = UpdateModalAction::SkipVersion(info.version.clone());
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Later").clicked() {
                                self.modal_open = false;
                            }
                            if info.asset.is_some() && ui.button("GitHub Page").clicked() {
                                let url = if info.html_url.is_empty() {
                                    RELEASES_PAGE_URL.to_string()
                                } else {
                                    info.html_url.clone()
                                };
                                action = UpdateModalAction::OpenReleasePage(url);
                            }
                        });
                    });
                }
                UpdateStatus::Downloading {
                    info,
                    downloaded,
                    total,
                } => {
                    render_release_header(ui, &info, theme);
                    ui.add_space(4.0);
                    let frac = if total > 0 {
                        (downloaded as f32 / total as f32).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let mb_done = downloaded as f64 / (1024.0 * 1024.0);
                    let progress_text = if total > 0 {
                        let mb_tot = total as f64 / (1024.0 * 1024.0);
                        format!("Downloading v{}... {mb_done:.1} / {mb_tot:.1} MB", info.version)
                    } else {
                        format!("Downloading v{}... {mb_done:.1} MB", info.version)
                    };
                    ui.add(
                        egui::ProgressBar::new(frac)
                            .text(progress_text)
                            .animate(true),
                    );
                    ui.add_space(8.0);
                }
                UpdateStatus::ReadyToInstall { info, .. } => {
                    render_release_header(ui, &info, theme);
                    ui.label(
                        RichText::new(format!(
                            "Markdown Studio v{} is downloaded and ready to install.",
                            info.version
                        ))
                        .size(13.0)
                        .color(theme.text_primary),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let install_btn = egui::Button::new(
                            RichText::new("Install & Restart Now")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(theme.accent)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(6));
                        if ui.add(install_btn).clicked() {
                            action = UpdateModalAction::InstallAndRestart;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Cancel").clicked() {
                                self.modal_open = false;
                            }
                        });
                    });
                }
                UpdateStatus::Error {
                    message,
                    open_releases_fallback,
                } => {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Update could not be completed")
                            .strong()
                            .size(14.0)
                            .color(theme.warning_amber),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(message)
                            .size(12.5)
                            .color(theme.text_primary),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if open_releases_fallback
                            && ui.button("Open GitHub Releases").clicked()
                        {
                            action = UpdateModalAction::OpenReleasePage(
                                RELEASES_PAGE_URL.to_string(),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button("Close").clicked() {
                                self.modal_open = false;
                            }
                        });
                    });
                }
            });

        if !keep_open {
            self.modal_open = false;
        }
        action
    }
}

fn render_release_header(ui: &mut egui::Ui, info: &ReleaseInfo, theme: &WordTheme) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Markdown Studio v{} is available", info.version))
                .strong()
                .size(15.0)
                .color(theme.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("Current: v{APP_VERSION}"))
                    .size(11.5)
                    .color(theme.text_muted),
            );
        });
    });
    if !info.published_at.is_empty() {
        let date_only = info
            .published_at
            .split('T')
            .next()
            .unwrap_or(&info.published_at);
        let size_note = info
            .asset
            .as_ref()
            .filter(|a| a.size > 0)
            .map(|a| format!("  ·  {:.1} MB", a.size as f64 / (1024.0 * 1024.0)))
            .unwrap_or_default();
        ui.label(
            RichText::new(format!("Released {date_only}{size_note}"))
                .size(11.5)
                .color(theme.text_muted),
        );
    }
    ui.add_space(6.0);
    ui.label(
        RichText::new("What's Changed")
            .strong()
            .size(12.5)
            .color(theme.accent),
    );
    ui.add_space(4.0);
}

/// Renders scrollable release notes inside Settings or the Update modal.
pub fn render_release_notes_box(
    ui: &mut egui::Ui,
    body: &str,
    theme: &WordTheme,
    max_height: f32,
) {
    let display_notes = if body.trim().is_empty() {
        "No release notes were provided for this release."
    } else {
        body.trim()
    };
    egui::Frame::new()
        .fill(theme.pill_bg)
        .stroke(Stroke::new(1.0_f32, theme.border_subtle))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            egui::ScrollArea::vertical()
                .max_height(max_height)
                .id_salt("update_whats_changed_scroll")
                .show(ui, |ui| {
                    for line in display_notes.lines() {
                        let trimmed = line.trim_end();
                        if trimmed.is_empty() {
                            ui.add_space(4.0);
                        } else if let Some(h) = trimmed.strip_prefix("### ") {
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(h.trim())
                                    .strong()
                                    .size(12.5)
                                    .color(theme.accent),
                            );
                        } else if let Some(h) = trimmed.strip_prefix("## ") {
                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(h.trim())
                                    .strong()
                                    .size(13.0)
                                    .color(theme.text_primary),
                            );
                        } else {
                            ui.label(
                                RichText::new(trimmed)
                                    .size(12.0)
                                    .color(theme.text_primary),
                            );
                        }
                    }
                });
        });
}

/// Removes leftover `<exe>.old` left behind from an earlier self-update on Windows.
pub fn cleanup_old_binary_on_startup() {
    let Ok(cur) = std::env::current_exe() else {
        return;
    };
    let old = old_backup_path_for(&cur);
    if old.exists() {
        let _ = fs::remove_file(&old);
    }
}

fn old_backup_path_for(exe: &Path) -> PathBuf {
    let mut name = exe
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "Markdown Studio.exe".into());
    name.push(".old");
    exe.with_file_name(name)
}

fn current_exe_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Could not determine current executable path: {e}"))?;
    exe.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| "Current executable has no parent directory.".to_string())
}

pub fn normalize_version_str(raw: &str) -> &str {
    let t = raw.trim();
    t.strip_prefix('v')
        .or_else(|| t.strip_prefix('V'))
        .unwrap_or(t)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedSemver {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    pub prerelease: bool,
}

pub fn parse_semver(raw: &str) -> Option<ParsedSemver> {
    let clean = normalize_version_str(raw);
    let (core, prerelease) = match clean.split_once(['-', '+']) {
        Some((lhs, _rhs)) if clean.contains('-') => (lhs, true),
        Some((lhs, _)) => (lhs, false),
        None => (clean, false),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
    Some(ParsedSemver {
        major,
        minor,
        patch,
        prerelease,
    })
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    let Some(l) = parse_semver(latest) else {
        return false;
    };
    let Some(c) = parse_semver(current) else {
        return false;
    };
    (l.major, l.minor, l.patch, !l.prerelease) > (c.major, c.minor, c.patch, !c.prerelease)
}

pub fn is_trusted_github_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.len() < 8
        || !trimmed[..8].eq_ignore_ascii_case("https://")
        || trimmed.chars().any(|c| c.is_control())
    {
        return false;
    }
    let after_scheme = &trimmed[8..];
    let authority = after_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = if let Some((h, port)) = authority.split_once(':') {
        if port != "443" {
            return false;
        }
        h
    } else {
        authority
    };
    let host_lower = host.to_ascii_lowercase();
    TRUSTED_GITHUB_HOSTS.contains(&host_lower.as_str())
}

fn updater_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .max_redirects_will_error(false)
        .user_agent(format!("MarkdownStudio/{APP_VERSION}"))
        .build();
    ureq::Agent::new_with_config(config)
}

fn updater_download_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(300)))
        .max_redirects(0)
        .max_redirects_will_error(false)
        .user_agent(format!("MarkdownStudio/{APP_VERSION}"))
        .build();
    ureq::Agent::new_with_config(config)
}

fn fetch_trusted_text(url: &str, max_bytes: u64, accept_header: Option<&str>) -> Result<String, String> {
    let agent = updater_agent();
    let mut current = url.trim().to_string();
    for _hop in 0..=5 {
        if !is_trusted_github_url(&current) {
            return Err(format!("Blocked untrusted URL host: {current}"));
        }
        let mut req = agent.get(&current);
        if let Some(acc) = accept_header {
            req = req.header("Accept", acc);
        }
        let resp = req
            .call()
            .map_err(|e| format!("Network request failed: {e}"))?;
        if resp.status().is_redirection() {
            let loc = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| "Redirect response missing Location header".to_string())?;
            let resolved = resolve_github_redirect(&current, loc)?;
            current = resolved;
            continue;
        }
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(format!("GitHub returned HTTP {status}"));
        }
        let bytes = resp
            .into_body()
            .with_config()
            .limit(max_bytes)
            .read_to_vec()
            .map_err(|e| format!("Failed reading response body: {e}"))?;
        return String::from_utf8(bytes)
            .map_err(|_| "GitHub response was not valid UTF-8".to_string());
    }
    Err("Too many redirects while contacting GitHub".to_string())
}

fn resolve_github_redirect(current: &str, location: &str) -> Result<String, String> {
    let loc = location.trim();
    if is_trusted_github_url(loc) {
        return Ok(loc.to_string());
    }
    if loc.starts_with('/') {
        let after_scheme = current
            .get(8..)
            .ok_or_else(|| "Invalid redirect base URL".to_string())?;
        let authority = after_scheme
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default();
        let candidate = format!("https://{authority}{loc}");
        if is_trusted_github_url(&candidate) {
            return Ok(candidate);
        }
    }
    Err(format!("Blocked redirect to untrusted location: {loc}"))
}

fn fetch_latest_release_checked() -> Result<CheckOutcome, String> {
    let json_text = fetch_trusted_text(
        RELEASES_LATEST_URL,
        MAX_RELEASE_JSON_BYTES,
        Some("application/vnd.github+json"),
    )?;
    let mut info = parse_github_release_json(&json_text)?;
    if !is_newer_version(&info.version, APP_VERSION) {
        return Ok(CheckOutcome::UpToDate(info.version));
    }
    if info.body.trim().is_empty()
        && let Ok(changelog_md) = fetch_trusted_text(CHANGELOG_RAW_URL, MAX_CHANGELOG_BYTES, None)
        && let Some(notes) = extract_changelog_section(&changelog_md, &info.version)
    {
        info.body = notes;
    }
    Ok(CheckOutcome::Available(Box::new(info)))
}

/// Parses the GitHub Releases API JSON response without pulling in `serde`.
pub fn parse_github_release_json(raw: &str) -> Result<ReleaseInfo, String> {
    let fields = top_level_json_object_fields(raw)
        .ok_or_else(|| "Invalid GitHub Releases JSON object".to_string())?;

    let mut tag_name = String::new();
    let mut title = String::new();
    let mut body = String::new();
    let mut html_url = String::new();
    let mut published_at = String::new();
    let mut assets_slice: Option<&str> = None;

    for (key, val) in fields {
        match key.as_str() {
            "tag_name" => {
                if let Some((s, _)) = parse_json_string_at(val) {
                    tag_name = s;
                }
            }
            "name" => {
                if let Some((s, _)) = parse_json_string_at(val) {
                    title = s;
                }
            }
            "body" => {
                if let Some((s, _)) = parse_json_string_at(val) {
                    body = s;
                }
            }
            "html_url" => {
                if let Some((s, _)) = parse_json_string_at(val)
                    && is_trusted_github_url(&s)
                {
                    html_url = s;
                }
            }
            "published_at" => {
                if let Some((s, _)) = parse_json_string_at(val) {
                    published_at = s;
                }
            }
            "assets" => {
                assets_slice = Some(val);
            }
            _ => {}
        }
    }

    if tag_name.trim().is_empty() {
        return Err("GitHub release payload missing tag_name".to_string());
    }
    let version = normalize_version_str(&tag_name).to_string();
    if title.trim().is_empty() {
        title = format!("Markdown Studio v{version}");
    }
    if html_url.is_empty() {
        html_url = RELEASES_PAGE_URL.to_string();
    }

    let assets = assets_slice
        .map(parse_release_assets_array)
        .unwrap_or_default();
    let mut asset = select_platform_asset(&assets, std::env::consts::OS);
    if let Some(ref mut chosen) = asset
        && chosen.checksum_url.is_none()
    {
        chosen.checksum_url = find_checksum_asset_url(&assets, &chosen.name);
    }

    Ok(ReleaseInfo {
        tag_name,
        version,
        title,
        body,
        html_url,
        published_at,
        asset,
    })
}

fn parse_release_assets_array(arr_slice: &str) -> Vec<ReleaseAsset> {
    let mut out = Vec::new();
    let mut rest = match arr_slice.trim_start().strip_prefix('[') {
        Some(r) => r,
        None => return out,
    };
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        if rest.is_empty() || rest.starts_with(']') {
            break;
        }
        if rest.starts_with('{') {
            let Some(end_idx) = find_matching_bracket_end(rest, '{', '}') else {
                break;
            };
            let obj = &rest[..=end_idx];
            let name = extract_str_field(obj, "name").unwrap_or_default();
            let download_url =
                extract_str_field(obj, "browser_download_url").unwrap_or_default();
            let size = find_json_value_slice(obj, "size")
                .and_then(|v| {
                    let digits: String = v.chars().take_while(|c| c.is_ascii_digit()).collect();
                    digits.parse::<u64>().ok()
                })
                .unwrap_or(0);
            let sha256_hex = extract_str_field(obj, "digest").and_then(|d| {
                let hex = d.trim().strip_prefix("sha256:")?;
                (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
                    .then(|| hex.to_ascii_lowercase())
            });
            if !name.is_empty() && is_trusted_github_url(&download_url) {
                out.push(ReleaseAsset {
                    name,
                    download_url,
                    size,
                    sha256_hex,
                    checksum_url: None,
                });
            }
            rest = &rest[end_idx + 1..];
        } else {
            break;
        }
    }
    out
}

fn find_checksum_asset_url(assets: &[ReleaseAsset], target_name: &str) -> Option<String> {
    let per_asset = format!("{target_name}.sha256");
    if let Some(a) = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&per_asset))
    {
        return Some(a.download_url.clone());
    }
    assets
        .iter()
        .find(|a| {
            let low = a.name.to_ascii_lowercase();
            low == "sha256sums.txt"
                || low == "sha256sums"
                || (low.starts_with("sha256sums") && low.ends_with(".txt"))
        })
        .map(|a| a.download_url.clone())
}

pub fn select_platform_asset(assets: &[ReleaseAsset], target_os: &str) -> Option<ReleaseAsset> {
    select_platform_asset_for_arch(assets, target_os, std::env::consts::ARCH)
}

pub fn select_platform_asset_for_arch(
    assets: &[ReleaseAsset],
    target_os: &str,
    target_arch: &str,
) -> Option<ReleaseAsset> {
    let arch_tag = match target_arch {
        "x86_64" | "amd64" => "x86_64",
        "aarch64" | "arm64" => "aarch64",
        other => other,
    };
    let exact_name = match (target_os, arch_tag) {
        ("windows", "x86_64") => "Markdown-Studio-windows-x86_64.exe",
        ("windows", "aarch64") => "Markdown-Studio-windows-aarch64.exe",
        ("linux", "x86_64") => "Markdown-Studio-linux-x86_64.tar.gz",
        ("linux", "aarch64") => "Markdown-Studio-linux-aarch64.tar.gz",
        ("macos", "x86_64" | "aarch64") => "Markdown-Studio-macos-universal.tar.gz",
        _ => return None,
    };
    if let Some(exact) = assets.iter().find(|a| a.name.eq_ignore_ascii_case(exact_name)) {
        return Some(exact.clone());
    }
    assets
        .iter()
        .find(|a| {
            let low = a.name.to_ascii_lowercase();
            if low.ends_with(".sha256") {
                return false;
            }
            match target_os {
                "windows" => low.ends_with(".exe") && low.contains("windows") && low.contains(arch_tag),
                "linux" => low.ends_with(".tar.gz") && low.contains("linux") && low.contains(arch_tag),
                "macos" => {
                    low.ends_with(".tar.gz")
                        && low.contains("macos")
                        && (low.contains("universal") || low.contains(arch_tag))
                }
                _ => false,
            }
        })
        .cloned()
}

/// Extracts the release notes block for `version` (or the latest top section) from `changelog.md`.
pub fn extract_changelog_section(changelog_md: &str, version: &str) -> Option<String> {
    let clean_ver = normalize_version_str(version);
    let mut lines = changelog_md.lines().peekable();
    let mut found_header = false;
    let mut fallback_lines: Option<Vec<&str>> = None;
    let mut collected = Vec::new();

    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if trimmed.starts_with("## ") {
            if found_header {
                break;
            }
            if trimmed.contains(clean_ver) {
                found_header = true;
                continue;
            }
            if fallback_lines.is_none() {
                let mut fb = Vec::new();
                while let Some(&next_l) = lines.peek() {
                    if next_l.trim().starts_with("## ") {
                        break;
                    }
                    fb.push(lines.next().unwrap_or_default());
                }
                fallback_lines = Some(fb);
            }
        } else if found_header {
            collected.push(line);
        }
    }

    let chosen = if found_header {
        collected
    } else {
        fallback_lines.unwrap_or_default()
    };
    let joined = chosen.join("\n").trim().to_string();
    (!joined.is_empty()).then_some(joined)
}

fn download_update_to_temp(
    asset: &ReleaseAsset,
    dest_dir: &Path,
    mut on_progress: impl FnMut(u64, u64),
) -> Result<PathBuf, DownloadErr> {
    if !is_trusted_github_url(&asset.download_url) {
        return Err(DownloadErr {
            message: format!("Untrusted download URL: {}", asset.download_url),
            open_releases_fallback: true,
        });
    }
    let write_probe = dest_dir.join(format!(".md_studio_probe_{}.tmp", std::process::id()));
    match fs::File::create(&write_probe) {
        Ok(f) => {
            drop(f);
            let _ = fs::remove_file(&write_probe);
        }
        Err(e) => {
            return Err(DownloadErr {
                message: format!(
                    "Cannot write to application folder ({}): {e}. Download manually from GitHub Releases.",
                    dest_dir.display()
                ),
                open_releases_fallback: true,
            });
        }
    }

    let agent = updater_download_agent();
    let mut current = asset.download_url.clone();
    let resp = {
        let mut final_resp = None;
        for _hop in 0..=5 {
            if !is_trusted_github_url(&current) {
                return Err(DownloadErr {
                    message: format!("Blocked untrusted download host: {current}"),
                    open_releases_fallback: true,
                });
            }
            let r = agent.get(&current).call().map_err(|e| DownloadErr {
                message: format!("Download request failed: {e}"),
                open_releases_fallback: true,
            })?;
            if r.status().is_redirection() {
                let loc = r
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| DownloadErr {
                        message: "Download redirect missing Location header".to_string(),
                        open_releases_fallback: true,
                    })?;
                current = resolve_github_redirect(&current, loc).map_err(|msg| DownloadErr {
                    message: msg,
                    open_releases_fallback: true,
                })?;
                continue;
            }
            let code = r.status().as_u16();
            if !(200..300).contains(&code) {
                return Err(DownloadErr {
                    message: format!("GitHub download returned HTTP {code}"),
                    open_releases_fallback: true,
                });
            }
            final_resp = Some(r);
            break;
        }
        final_resp.ok_or_else(|| DownloadErr {
            message: "Too many redirects during update download".to_string(),
            open_releases_fallback: true,
        })?
    };

    let content_len = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(asset.size);
    if content_len > MAX_UPDATE_BINARY_BYTES {
        return Err(DownloadErr {
            message: "Release binary exceeds maximum allowed update size.".to_string(),
            open_releases_fallback: true,
        });
    }

    let mut body = resp.into_body();
    let mut body_reader = body
        .with_config()
        .limit(MAX_UPDATE_BINARY_BYTES)
        .reader();

    let mut raw_bytes = Vec::with_capacity((content_len as usize).min(64 * 1024 * 1024));
    let mut chunk = [0u8; 64 * 1024];
    let mut last_notify = Instant::now();
    loop {
        let n = body_reader.read(&mut chunk).map_err(|e| DownloadErr {
            message: format!("Error reading update stream: {e}"),
            open_releases_fallback: true,
        })?;
        if n == 0 {
            break;
        }
        if raw_bytes.len() as u64 + n as u64 > MAX_UPDATE_BINARY_BYTES {
            return Err(DownloadErr {
                message: "Downloaded update exceeded 150 MB safety limit.".to_string(),
                open_releases_fallback: true,
            });
        }
        raw_bytes.extend_from_slice(&chunk[..n]);
        if last_notify.elapsed() >= Duration::from_millis(50) {
            on_progress(raw_bytes.len() as u64, content_len);
            last_notify = Instant::now();
        }
    }
    on_progress(raw_bytes.len() as u64, content_len);

    if asset.size > 0 && raw_bytes.len() as u64 != asset.size {
        return Err(DownloadErr {
            message: format!(
                "Downloaded file size mismatch (got {} bytes, expected {} bytes).",
                raw_bytes.len(),
                asset.size
            ),
            open_releases_fallback: true,
        });
    }

    let expected_sha256 = if let Some(ref hex) = asset.sha256_hex {
        Some(hex.clone())
    } else if let Some(ref sum_url) = asset.checksum_url {
        let sum_text = fetch_trusted_text(sum_url, 256 * 1024, None).map_err(|msg| DownloadErr {
            message: format!("Failed to fetch SHA-256 checksum manifest: {msg}"),
            open_releases_fallback: true,
        })?;
        let parsed = parse_sha256sums_for_asset(&sum_text, &asset.name).ok_or_else(|| DownloadErr {
            message: format!("SHA-256 checksum entry missing for {}", asset.name),
            open_releases_fallback: true,
        })?;
        Some(parsed)
    } else {
        None
    };

    if let Some(expected) = expected_sha256 {
        let actual = sha256_hex(&raw_bytes);
        if !actual.eq_ignore_ascii_case(&expected) {
            return Err(DownloadErr {
                message: format!(
                    "SHA-256 checksum verification failed for {} (expected {expected}, got {actual}).",
                    asset.name
                ),
                open_releases_fallback: true,
            });
        }
    }

    let exec_bytes = if asset.name.to_ascii_lowercase().ends_with(".tar.gz") {
        extract_binary_from_tar_gz(&raw_bytes).map_err(|msg| DownloadErr {
            message: msg,
            open_releases_fallback: true,
        })?
    } else {
        raw_bytes
    };

    if !validate_executable_for_arch(&exec_bytes, std::env::consts::OS, std::env::consts::ARCH) {
        return Err(DownloadErr {
            message: "Downloaded update file failed executable header or architecture verification."
                .to_string(),
            open_releases_fallback: true,
        });
    }

    let staged_path = dest_dir.join(format!(".markdown_studio_update_{}.tmp", std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&staged_path)?;
        f.write_all(&exec_bytes)?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&staged_path);
        return Err(DownloadErr {
            message: format!("Failed to stage update binary: {e}"),
            open_releases_fallback: true,
        });
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&staged_path, fs::Permissions::from_mode(0o755));
    }

    Ok(staged_path)
}

pub fn validate_executable_magic(bytes: &[u8], target_os: &str) -> bool {
    match target_os {
        "windows" => bytes.len() >= 2 && &bytes[..2] == b"MZ",
        "linux" => bytes.len() >= 4 && &bytes[..4] == b"\x7fELF",
        "macos" => {
            bytes.len() >= 4
                && matches!(
                    &bytes[..4],
                    [0xFE, 0xED, 0xFA, 0xCF]
                        | [0xCF, 0xFA, 0xED, 0xFE]
                        | [0xCA, 0xFE, 0xBA, 0xBE]
                        | [0xBE, 0xBA, 0xFE, 0xCA]
                )
        }
        _ => false,
    }
}

/// Verifies both executable magic header and CPU architecture machine fields when full headers are present.
pub fn validate_executable_for_arch(bytes: &[u8], target_os: &str, target_arch: &str) -> bool {
    if !validate_executable_magic(bytes, target_os) {
        return false;
    }
    match target_os {
        "windows" => {
            if bytes.len() < 64 {
                return false;
            }
            let pe_off = u32::from_le_bytes([bytes[60], bytes[61], bytes[62], bytes[63]]) as usize;
            let Some(coff_end) = pe_off.checked_add(6) else {
                return false;
            };
            if coff_end > bytes.len() || &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
                return false;
            }
            let machine = u16::from_le_bytes([bytes[pe_off + 4], bytes[pe_off + 5]]);
            match target_arch {
                "x86_64" | "amd64" => machine == 0x8664,
                "aarch64" | "arm64" => machine == 0xAA64,
                "x86" => machine == 0x014C,
                _ => false,
            }
        }
        "linux" => {
            if bytes.len() < 20 {
                return false;
            }
            let e_machine = if bytes[5] == 2 {
                u16::from_be_bytes([bytes[18], bytes[19]])
            } else {
                u16::from_le_bytes([bytes[18], bytes[19]])
            };
            match target_arch {
                "x86_64" | "amd64" => e_machine == 0x003E,
                "aarch64" | "arm64" => e_machine == 0x00B7,
                _ => false,
            }
        }
        "macos" => {
            // Universal fat header (0xCAFEBABE / 0xBEBAFECA) supports both architectures.
            matches!(&bytes[..4], [0xCA, 0xFE, 0xBA, 0xBE] | [0xBE, 0xBA, 0xFE, 0xCA]) || {
                if bytes.len() < 8 {
                    return false;
                }
                let cputype = if bytes[..4] == [0xFE, 0xED, 0xFA, 0xCF] {
                    u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]])
                } else {
                    u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]])
                };
                match target_arch {
                    "x86_64" | "amd64" => cputype == 0x0100_0007,
                    "aarch64" | "arm64" => cputype == 0x0100_000C,
                    _ => false,
                }
            }
        }
        _ => false,
    }
}

/// Parses a `SHA256SUMS` or `<asset>.sha256` file for `asset_name`.
pub fn parse_sha256sums_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    let mut single_hash: Option<String> = None;
    let mut line_count = 0usize;
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        line_count += 1;
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let lower_hash = hash.to_ascii_lowercase();
        if let Some(file_part) = parts.next() {
            let clean = file_part.trim_start_matches('*');
            let base = clean.rsplit(['/', '\\']).next().unwrap_or(clean);
            if base.eq_ignore_ascii_case(asset_name) {
                return Some(lower_hash);
            }
        } else {
            single_hash = Some(lower_hash);
        }
    }
    if line_count == 1 {
        single_hash
    } else {
        None
    }
}

/// Zero-dependency FIPS 180-4 SHA-256 digest returned as lowercase hex.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity((data.len() + 9).div_ceil(64) * 64);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for block in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        let next = [a, b, c, d, e, f, g, hh];
        for (slot, delta) in h.iter_mut().zip(next) {
            *slot = slot.wrapping_add(delta);
        }
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(out, "{word:08x}");
    }
    out
}

/// Extracts the `markdown_studio` binary payload from a `.tar.gz` archive in memory.
pub fn extract_binary_from_tar_gz(tar_gz_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut decoder = GzDecoder::new(tar_gz_bytes);
    let mut tar_bytes = Vec::new();
    decoder
        .by_ref()
        .take(MAX_UPDATE_BINARY_BYTES + 1)
        .read_to_end(&mut tar_bytes)
        .map_err(|e| format!("Failed to decompress update archive: {e}"))?;
    if tar_bytes.len() as u64 > MAX_UPDATE_BINARY_BYTES {
        return Err("Decompressed update archive exceeded safety limit.".to_string());
    }

    let mut offset = 0usize;
    let mut gnu_long_name: Option<String> = None;
    while offset + 512 <= tar_bytes.len() {
        let header = &tar_bytes[offset..offset + 512];
        offset += 512;
        if header.iter().all(|&b| b == 0) {
            break;
        }
        let name_raw = gnu_long_name
            .take()
            .unwrap_or_else(|| read_c_str(&header[0..100]));
        let size = parse_tar_octal(&header[124..136])
            .ok_or_else(|| "Corrupt tar entry size in update archive.".to_string())?;
        let typeflag = header[156];
        let aligned = size.div_ceil(512) * 512;
        if offset.saturating_add(aligned) > tar_bytes.len() {
            return Err("Truncated tar entry in update archive.".to_string());
        }
        let payload = &tar_bytes[offset..offset + size];
        offset += aligned;

        if typeflag == b'L' {
            let long_str = String::from_utf8_lossy(payload)
                .trim_end_matches('\0')
                .to_string();
            gnu_long_name = Some(long_str);
            continue;
        }

        if typeflag == b'0' || typeflag == 0 {
            let base = name_raw.rsplit(['/', '\\']).next().unwrap_or(&name_raw);
            if base == "markdown_studio" || base == "markdown_studio.exe" {
                return Ok(payload.to_vec());
            }
        }
    }
    Err("Update archive did not contain the markdown_studio executable.".to_string())
}

fn read_c_str(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).to_string()
}

fn parse_tar_octal(slice: &[u8]) -> Option<usize> {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    let s = std::str::from_utf8(&slice[..end]).ok()?.trim();
    if s.is_empty() {
        return Some(0);
    }
    usize::from_str_radix(s, 8).ok()
}

/// Atomically swaps the running executable with `staged_path` and launches the new version.
pub fn apply_staged_update_and_relaunch(staged_path: &Path) -> Result<(), String> {
    if !staged_path.exists() {
        return Err("Downloaded update file is no longer present on disk.".to_string());
    }
    let current_exe = std::env::current_exe()
        .map_err(|e| format!("Could not resolve executable path: {e}"))?;
    let old_exe = old_backup_path_for(&current_exe);
    if old_exe.exists() {
        let _ = fs::remove_file(&old_exe);
    }

    fs::rename(&current_exe, &old_exe).map_err(|e| {
        format!(
            "Could not move running executable aside ({}): {e}",
            current_exe.display()
        )
    })?;

    if let Err(e) = fs::rename(staged_path, &current_exe) {
        let _ = fs::rename(&old_exe, &current_exe);
        return Err(format!("Could not install new executable: {e}"));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&current_exe, fs::Permissions::from_mode(0o755));
    }

    Command::new(&current_exe).spawn().map_err(|e| {
        format!(
            "Update installed, but relaunch failed ({}): {e}",
            current_exe.display()
        )
    })?;
    Ok(())
}

fn top_level_json_object_fields(raw: &str) -> Option<Vec<(String, &str)>> {
    let s = raw.trim_start();
    let bytes = s.as_bytes();
    if *bytes.first()? != b'{' {
        return None;
    }
    let mut fields = Vec::new();
    let mut i = 1usize;
    let n = s.len();

    while i < n {
        while i < n && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r' | b',') {
            i += 1;
        }
        if i >= n || bytes[i] == b'}' {
            break;
        }
        if bytes[i] != b'"' {
            return None;
        }
        let (key, after_key) = parse_json_string_at(&s[i..])?;
        i = n - after_key.len();
        while i < n && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= n || bytes[i] != b':' {
            return None;
        }
        i += 1;
        while i < n && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= n {
            break;
        }
        let val_slice = &s[i..];
        fields.push((key, val_slice));
        i += json_value_span_len(val_slice)?;
    }

    Some(fields)
}

fn json_value_span_len(s: &str) -> Option<usize> {
    let first = *s.as_bytes().first()?;
    match first {
        b'"' => {
            let (_, after) = parse_json_string_at(s)?;
            Some(s.len() - after.len())
        }
        b'{' => find_matching_bracket_end(s, '{', '}').map(|idx| idx + 1),
        b'[' => find_matching_bracket_end(s, '[', ']').map(|idx| idx + 1),
        _ => {
            let end = s
                .find([',', '}', ']', '\n', '\r'])
                .unwrap_or(s.len());
            Some(end)
        }
    }
}

fn find_matching_bracket_end(s: &str, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in s.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else if ch == '"' {
            in_string = true;
        } else if ch == open {
            depth += 1;
        } else if ch == close {
            depth = depth.checked_sub(1)?;
            if depth == 0 {
                return Some(idx);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::GzEncoder;

    #[test]
    fn semver_parsing_and_comparison_handles_v_prefix_and_prerelease() {
        assert!(is_newer_version("0.8.8", "0.8.7"));
        assert!(is_newer_version("v1.0.0", "0.9.99"));
        assert!(!is_newer_version("v0.8.7", "0.8.7"));
        assert!(!is_newer_version("0.8.6", "0.8.7"));
        assert!(!is_newer_version("0.8.7-beta.1", "0.8.7"));
        assert!(is_newer_version("0.8.7", "0.8.7-beta.1"));
        assert!(!is_newer_version("invalid", "0.8.7"));
    }

    #[test]
    fn trusted_github_url_allowlist_blocks_spoofing_and_http() {
        assert!(is_trusted_github_url(
            "https://api.github.com/repos/abdullahgharib/markdown-studio/releases/latest"
        ));
        assert!(is_trusted_github_url(
            "https://objects.githubusercontent.com/github-production-release-asset/123"
        ));
        assert!(is_trusted_github_url(
            "https://release-assets.githubusercontent.com/foo/bar"
        ));
        assert!(!is_trusted_github_url("http://github.com/a/b"));
        assert!(!is_trusted_github_url("https://evil.com/github.com"));
        assert!(!is_trusted_github_url("https://user@github.com/a/b"));
        assert!(!is_trusted_github_url("https://github.com:8443/a/b"));
    }

    #[test]
    fn parses_github_release_json_ignoring_nested_author_fields() {
        let payload = r###"{
            "url": "https://api.github.com/repos/abdullahgharib/markdown-studio/releases/1",
            "author": {
                "name": "Wrong Nested Author Name",
                "html_url": "https://github.com/wrong"
            },
            "tag_name": "v0.9.0",
            "name": "Markdown Studio v0.9.0 — Great Update",
            "html_url": "https://github.com/abdullahgharib/markdown-studio/releases/tag/v0.9.0",
            "published_at": "2026-11-28T03:00:00Z",
            "body": "## What's Changed\n- Fixed WYSIWYG Enter\n- Added Auto-Updater",
            "assets": [
                {
                    "name": "Markdown-Studio-linux-x86_64.tar.gz",
                    "size": 4096,
                    "browser_download_url": "https://github.com/abdullahgharib/markdown-studio/releases/download/v0.9.0/Markdown-Studio-linux-x86_64.tar.gz"
                },
                {
                    "name": "Markdown-Studio-windows-x86_64.exe",
                    "size": 8192,
                    "browser_download_url": "https://github.com/abdullahgharib/markdown-studio/releases/download/v0.9.0/Markdown-Studio-windows-x86_64.exe"
                },
                {
                    "name": "Markdown-Studio-macos-universal.tar.gz",
                    "size": 6144,
                    "browser_download_url": "https://github.com/abdullahgharib/markdown-studio/releases/download/v0.9.0/Markdown-Studio-macos-universal.tar.gz"
                }
            ]
        }"###;

        let info = parse_github_release_json(payload).expect("release JSON must parse");
        assert_eq!(info.tag_name, "v0.9.0");
        assert_eq!(info.version, "0.9.0");
        assert_eq!(info.title, "Markdown Studio v0.9.0 — Great Update");
        assert_eq!(
            info.html_url,
            "https://github.com/abdullahgharib/markdown-studio/releases/tag/v0.9.0"
        );
        assert!(info.body.contains("Fixed WYSIWYG Enter"));
        let asset = info.asset.expect("current OS asset must match");
        match std::env::consts::OS {
            "windows" => assert_eq!(asset.name, "Markdown-Studio-windows-x86_64.exe"),
            "linux" => assert_eq!(asset.name, "Markdown-Studio-linux-x86_64.tar.gz"),
            "macos" => assert_eq!(asset.name, "Markdown-Studio-macos-universal.tar.gz"),
            _ => {}
        }
    }

    #[test]
    fn extract_changelog_section_reads_matching_version() {
        let md = "# Changelog\n\n## [0.9.0] - 2026-12-01\n### Fixed\n- Fast Enter\n\n## [0.8.8] - 2026-11-28\n- Old\n";
        let section = extract_changelog_section(md, "0.9.0").expect("should find section");
        assert!(section.contains("Fast Enter"));
        assert!(!section.contains("Old"));
    }

    #[test]
    fn validate_executable_magic_checks_platform_headers() {
        assert!(validate_executable_magic(b"MZ\x90\x00", "windows"));
        assert!(!validate_executable_magic(b"<!DOCTYPE html>", "windows"));
        assert!(validate_executable_magic(b"\x7fELF\x02\x01", "linux"));
        assert!(validate_executable_magic(&[0xCF, 0xFA, 0xED, 0xFE], "macos"));
    }

    #[test]
    fn extract_binary_from_tar_gz_recovers_executable() {
        let payload = b"\x7fELFmockbinarycontent";
        let mut tar = vec![0u8; 1024];
        let name = b"markdown_studio";
        tar[..name.len()].copy_from_slice(name);
        let size_oct = format!("{:011o}\0", payload.len());
        tar[124..136].copy_from_slice(size_oct.as_bytes());
        tar[156] = b'0';
        tar[512..512 + payload.len()].copy_from_slice(payload);
        tar.extend_from_slice(&[0u8; 1024]);

        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&tar).unwrap();
        let gz = enc.finish().unwrap();

        let extracted = extract_binary_from_tar_gz(&gz).unwrap();
        assert_eq!(extracted, payload);
    }

    #[test]
    fn arch_selection_header_validation_sha256_and_strict_tar_reject_mismatches() {
        let assets = vec![
            ReleaseAsset {
                name: "Markdown-Studio-linux-x86_64.tar.gz".into(),
                download_url: "https://github.com/a/b/releases/download/v1/linux.tar.gz".into(),
                size: 100,
                sha256_hex: None,
                checksum_url: None,
            },
            ReleaseAsset {
                name: "Markdown-Studio-windows-x86_64.exe".into(),
                download_url: "https://github.com/a/b/releases/download/v1/win.exe".into(),
                size: 100,
                sha256_hex: None,
                checksum_url: None,
            },
            ReleaseAsset {
                name: "Markdown-Studio-macos-universal.tar.gz".into(),
                download_url: "https://github.com/a/b/releases/download/v1/mac.tar.gz".into(),
                size: 100,
                sha256_hex: None,
                checksum_url: None,
            },
        ];
        assert!(select_platform_asset_for_arch(&assets, "linux", "x86_64").is_some());
        assert!(select_platform_asset_for_arch(&assets, "linux", "aarch64").is_none());
        assert!(select_platform_asset_for_arch(&assets, "windows", "aarch64").is_none());
        assert!(select_platform_asset_for_arch(&assets, "macos", "aarch64").is_some());

        // PE x86_64 vs aarch64 header validation
        let mut pe = vec![0u8; 128];
        pe[0..2].copy_from_slice(b"MZ");
        pe[60..64].copy_from_slice(&64u32.to_le_bytes());
        pe[64..68].copy_from_slice(b"PE\0\0");
        pe[68..70].copy_from_slice(&0x8664u16.to_le_bytes());
        assert!(validate_executable_for_arch(&pe, "windows", "x86_64"));
        assert!(!validate_executable_for_arch(&pe, "windows", "aarch64"));

        // ELF x86_64 vs aarch64 header validation
        let mut elf = vec![0u8; 64];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[5] = 1; // little endian
        elf[18..20].copy_from_slice(&0x003Eu16.to_le_bytes());
        assert!(validate_executable_for_arch(&elf, "linux", "x86_64"));
        assert!(!validate_executable_for_arch(&elf, "linux", "aarch64"));

        // SHA-256 NIST vector for "abc"
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let sums = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  Markdown-Studio-linux-x86_64.tar.gz\n";
        assert_eq!(
            parse_sha256sums_for_asset(sums, "Markdown-Studio-linux-x86_64.tar.gz").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );

        // Tarball containing only LICENSE must be rejected
        let license = b"AGPLv3 license text";
        let mut tar = vec![0u8; 1024];
        tar[..7].copy_from_slice(b"LICENSE");
        let size_oct = format!("{:011o}\0", license.len());
        tar[124..136].copy_from_slice(size_oct.as_bytes());
        tar[156] = b'0';
        tar[512..512 + license.len()].copy_from_slice(license);
        tar.extend_from_slice(&[0u8; 1024]);
        let mut enc = GzEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&tar).unwrap();
        let gz = enc.finish().unwrap();
        assert!(extract_binary_from_tar_gz(&gz).is_err());
    }
}
