//! Non-blocking, opt-in GitHub release discovery. The host owns its UI and preferences.
use std::{sync::mpsc::{self, Receiver, TryRecvError}, thread, time::{Duration, Instant}};
use semver::Version;
use serde::Deserialize;

#[derive(Clone, Debug)]
pub struct Update { pub version: Version, pub url: String }
#[derive(Clone)]
pub struct Config {
    pub repository: &'static str,
    pub version: &'static str,
    pub asset: &'static str,
}
#[derive(Deserialize)]
struct Release { tag_name: String, draft: bool, prerelease: bool, assets: Vec<Asset> }
#[derive(Deserialize)]
struct Asset { name: String, browser_download_url: String }
fn version(s: &str) -> Option<Version> { Version::parse(s.strip_prefix('v').unwrap_or(s)).ok() }
fn select(releases: Vec<Release>, config: &Config, current: &Version) -> Option<Update> {
    releases.into_iter().filter_map(|r| {
        let v = version(&r.tag_name)?;
        if r.draft || &v <= current || (current.pre.is_empty() && (r.prerelease || !v.pre.is_empty())) { return None; }
        let expected = format!("https://github.com/{}/releases/download/{}/{}", config.repository, r.tag_name, config.asset);
        let a = r.assets.into_iter().find(|a| a.name == config.asset && a.browser_download_url == expected)?;
        Some(Update { version: v, url: a.browser_download_url })
    }).max_by(|a,b| a.version.cmp(&b.version))
}
fn check(config: Config, start: Instant) -> Result<Option<Update>, String> {
    let current = version(config.version).ok_or("Invalid installed version")?;
    let client = reqwest::blocking::Client::builder()
        .user_agent("PSX-Updater/0.1.0")
        .connect_timeout(Duration::from_secs(3))
        .redirect(reqwest::redirect::Policy::none())
        .build().map_err(|e| e.to_string())?;
    let mut best: Option<Update> = None;
    for page in 1.. {
        let remaining = Duration::from_secs(5).checked_sub(start.elapsed()).ok_or("Update check timed out")?;
        let url = format!("https://api.github.com/repos/{}/releases?per_page=100&page={page}", config.repository);
        let releases: Vec<Release> = client.get(url).timeout(remaining).send()
            .and_then(|r| r.error_for_status()).and_then(|r| r.json()).map_err(|e| e.to_string())?;
        let last = releases.len() < 100;
        if let Some(u) = select(releases, &config, &current) {
            if best.as_ref().map_or(true, |b| u.version > b.version) { best = Some(u); }
        }
        if start.elapsed() >= Duration::from_secs(5) { return Err("Update check timed out".into()); }
        if last { return Ok(best); }
    }
    unreachable!()
}
struct Job { receiver: Receiver<Result<Option<Update>, String>>, start: Instant, invalid: bool }
#[derive(Default)]
pub struct Checker { enabled: bool, job: Option<Job>, pending: bool }
impl Checker {
    /// Call on startup and preference changes. Never waits for a network worker.
    pub fn set_enabled(&mut self, enabled: bool, config: Config) {
        if enabled == self.enabled { return; }
        self.enabled = enabled;
        self.pending = enabled;
        if let Some(job) = &mut self.job { job.invalid = true; }
        self.start(config);
    }
    fn start(&mut self, config: Config) {
        if !self.enabled || !self.pending || self.job.is_some() { return; }
        self.pending = false;
        let (sender, receiver) = mpsc::channel();
        let start = Instant::now();
        if thread::Builder::new().name("psx-update".into()).spawn(move || {
            let _ = sender.send(check(config, start));
        }).is_ok() { self.job = Some(Job { receiver, start, invalid: false }); }
    }
    /// Poll from the host UI timer. Late and disabled results are discarded.
    /// No worker is joined, even when the checker is dropped.
    pub fn poll(&mut self, config: Config) -> Option<Result<Option<Update>, String>> {
        let mut result = None;
        if let Some(job) = &mut self.job {
            if job.start.elapsed() >= Duration::from_secs(5) { job.invalid = true; }
            match job.receiver.try_recv() {
                Ok(value) => { if self.enabled && !job.invalid { result = Some(value); } self.job = None; }
                Err(TryRecvError::Disconnected) => { self.job = None; }
                Err(TryRecvError::Empty) => {}
            }
        }
        self.start(config);
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn config() -> Config { Config { repository: "owner/repo", version: "2.0.0-beta.5", asset: "app.exe" } }
    fn release(tag: &str, asset: &str) -> Release {
        Release { tag_name: tag.into(), draft: false, prerelease: true, assets: vec![Asset {
            name: asset.into(), browser_download_url: format!("https://github.com/owner/repo/releases/download/{tag}/{asset}")
        }] }
    }
    #[test] fn selects_compatible_newer_version() {
        let c = config();
        let result = select(vec![release("v2.0.0-beta.5","app.exe"), release("v2.0.0-beta.10","app.exe"), release("v2.0.0-beta.11","mac.zip")], &c, &version(c.version).unwrap()).unwrap();
        assert_eq!(result.version, version("2.0.0-beta.10").unwrap());
    }
    #[test] fn disabled_does_not_start_worker() {
        let mut checker = Checker::default();
        checker.set_enabled(false, config());
        assert!(checker.poll(config()).is_none());
        assert!(checker.job.is_none());
    }
    #[test] fn stable_ignores_prerelease() {
        assert!(select(vec![release("v2.1.0-beta.1","app.exe")], &config(), &version("2.0.0").unwrap()).is_none());
    }
}
