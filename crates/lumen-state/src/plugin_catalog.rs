//! The plugin gallery: catalogs the user added, what they list, and one-press installs.
//!
//! Catalogs load on a worker (network or file); the Plugins pane reads the loaded result. An
//! install downloads, verifies the pinned hash and installs through the same path as a folder
//! install, so the plugin still waits for the user's consent. See
//! `lumen_workspace::plugins::v2::catalog` for the format and the trust rules.

use lumen_core::jobs::{Job, JobPoll};
use lumen_workspace::plugins::v2::catalog::{self, Catalog, CatalogSource, EntrySource, Trust};
use lumen_workspace::plugins::v2::install::SystemGit;
use lumen_workspace::plugins::v2::semver::Version;

use crate::State;
use crate::i18n::{Arg, tr, tr_args};
use crate::plugin_host::UreqNet;
use crate::status::StatusMessage;

type Loaded = Vec<(CatalogSource, Result<Catalog, String>)>;

/// Catalog state kept next to the plugin host.
#[derive(Default)]
pub(crate) struct CatalogUi {
    loaded: Loaded,
    job: Option<Job<Loaded>>,
    /// Set once a load was asked for, so opening the pane loads once.
    pub(crate) asked: bool,
    /// The entry being installed (`<catalog>/<id>`), for the button state.
    installing: Option<String>,
}

impl CatalogUi {
    /// Fixture scenes load catalogs without a network.
    pub(crate) fn set_loaded(&mut self, loaded: Loaded) {
        self.loaded = loaded;
        self.asked = true;
    }
}

impl std::fmt::Debug for CatalogUi {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CatalogUi")
            .field("loaded", &self.loaded.len())
            .field("loading", &self.job.is_some())
            .finish_non_exhaustive()
    }
}

/// What a gallery row's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GalleryAction {
    Install,
    /// An older version is installed.
    Update,
    /// The same or a newer version is installed.
    Installed,
    /// An install is running.
    Installing,
}

/// One plugin a catalog offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GalleryRow {
    pub catalog: String,
    /// `signed 1a2b3c4d` or `unsigned`.
    pub trust: String,
    pub signed: bool,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub execution: String,
    pub capabilities: Vec<String>,
    /// `archive https://host/...` or `git https://...@abcdef123456`.
    pub origin: String,
    pub action: GalleryAction,
}

/// A catalog the user added and how its last load went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GallerySource {
    pub name: String,
    pub location: String,
    pub pinned_key: bool,
    pub trust: Option<String>,
    pub error: Option<String>,
    pub plugins: usize,
}

/// Everything the gallery section draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gallery {
    pub loading: bool,
    pub sources: Vec<GallerySource>,
    pub rows: Vec<GalleryRow>,
}

fn lumen_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_else(|| Version::new(0, 0, 0))
}

impl State {
    /// Load every catalog again (off the UI thread).
    pub fn plugin_catalog_refresh(&mut self) {
        let sources = catalog::load_sources(&self.host.data_dir);
        self.ext.plugin_host.catalog.asked = true;
        if sources.is_empty() {
            self.ext.plugin_host.catalog.loaded.clear();
            return;
        }
        self.ext.plugin_host.catalog.job = Some(Job::spawn(move || {
            sources
                .into_iter()
                .map(|source| {
                    let loaded = catalog::load_catalog(&UreqNet, &source);
                    (source, loaded)
                })
                .collect()
        }));
    }

    /// The Plugins pane opened: load once.
    pub fn plugin_catalog_ensure_loaded(&mut self) {
        if !self.ext.plugin_host.catalog.asked {
            self.plugin_catalog_refresh();
        }
    }

    /// Collect a finished catalog load. True when something changed.
    pub(crate) fn poll_plugin_catalog(&mut self) -> bool {
        let Some(job) = self.ext.plugin_host.catalog.job.as_ref() else {
            return false;
        };
        match job.poll() {
            JobPoll::Pending => false,
            JobPoll::Done(loaded) => {
                self.ext.plugin_host.catalog.loaded = loaded;
                self.ext.plugin_host.catalog.job = None;
                true
            }
            JobPoll::Lost => {
                self.ext.plugin_host.catalog.job = None;
                true
            }
        }
    }

    pub(crate) fn plugin_catalog_pending(&self) -> bool {
        self.ext.plugin_host.catalog.job.is_some()
    }

    /// The gallery for the pane: sources and the rows matching `query`.
    pub fn plugin_gallery(&self, query: &str) -> Gallery {
        let ui = &self.ext.plugin_host.catalog;
        let mut sources = Vec::new();
        let mut rows = Vec::new();
        let added = catalog::load_sources(&self.host.data_dir);
        let seed = added.is_empty().then(catalog::bundled);
        let mut listed: Vec<(String, &Catalog)> = seed
            .iter()
            .map(|found| (catalog::BUNDLED_NAME.to_owned(), found))
            .collect();
        for source in added {
            let loaded = ui
                .loaded
                .iter()
                .find(|(known, _)| known.name == source.name);
            let (trust, error, plugins) = match loaded.map(|(_, result)| result) {
                Some(Ok(found)) => (Some(found.trust.label()), None, found.entries.len()),
                Some(Err(err)) => (None, Some(err.clone()), 0),
                None => (None, None, 0),
            };
            sources.push(GallerySource {
                name: source.name.clone(),
                location: source.location.clone(),
                pinned_key: source.key.is_some(),
                trust,
                error,
                plugins,
            });
            if let Some((_, Ok(found))) = loaded {
                listed.push((source.name, found));
            }
        }
        for (name, found) in listed {
            for entry in found.search(query) {
                let installed = self
                    .ext
                    .plugins
                    .iter()
                    .find(|plugin| plugin.id == entry.id)
                    .map(|plugin| plugin.manifest.version.clone());
                let latest = Version::parse(&entry.version);
                let action = if ui.installing.as_deref() == Some(&format!("{}/{}", name, entry.id))
                {
                    GalleryAction::Installing
                } else {
                    match installed {
                        None => GalleryAction::Install,
                        Some(have) => match (Version::parse(&have), latest) {
                            (Some(have), Some(latest)) if have < latest => GalleryAction::Update,
                            _ => GalleryAction::Installed,
                        },
                    }
                };
                rows.push(GalleryRow {
                    catalog: name.clone(),
                    trust: found.trust.label(),
                    signed: matches!(found.trust, Trust::Signed(_)),
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    version: entry.version.clone(),
                    description: entry.description.clone(),
                    author: entry.author.clone(),
                    execution: entry.execution.clone(),
                    capabilities: entry.capabilities.clone(),
                    origin: match &entry.source {
                        EntrySource::Bundled { .. } => "bundled".to_owned(),
                        EntrySource::Archive { url, .. } => format!("archive {url}"),
                        EntrySource::Git { url, commit, .. } => {
                            format!("git {url}@{}", commit.chars().take(12).collect::<String>())
                        }
                    },
                    action,
                });
            }
        }
        Gallery {
            loading: ui.job.is_some(),
            sources,
            rows,
        }
    }

    /// Install `id` from the loaded catalog `catalog_name`.
    pub fn plugin_catalog_install(&mut self, catalog_name: &str, id: &str) {
        let found = self
            .ext
            .plugin_host
            .catalog
            .loaded
            .iter()
            .find(|(source, _)| source.name == catalog_name)
            .and_then(|(_, result)| result.as_ref().ok())
            .cloned()
            .or_else(|| {
                (catalog_name == catalog::BUNDLED_NAME
                    && catalog::load_sources(&self.host.data_dir).is_empty())
                .then(catalog::bundled)
            });
        let Some(found) = found else {
            self.status = StatusMessage::error(tr_args(
                "plugins.catalog.not_loaded",
                &[("name", Arg::Str(catalog_name))],
            ));
            return;
        };
        if self.ext.plugin_host.catalog.installing.is_some() {
            return;
        }
        let key = format!("{catalog_name}/{id}");
        self.ext.plugin_host.catalog.installing = Some(key);
        let (data_dir, work_id, shown) = (self.host.data_dir.clone(), id.to_owned(), id.to_owned());
        self.change_plugins(
            tr_args(
                "plugins.catalog.installing",
                &[("id", Arg::Str(id)), ("catalog", Arg::Str(catalog_name))],
            ),
            move |_| {
                catalog::install_entry(
                    &data_dir,
                    &UreqNet,
                    &SystemGit,
                    &lumen_version(),
                    &found,
                    &work_id,
                )
                .map(|_| ())
            },
            move |_| tr_args("plugins.catalog.installed", &[("id", Arg::Str(&shown))]),
        );
        // `change_plugins` reports through the status line; the button state resets on its next
        // poll, whichever way the install went.
    }

    /// Reset the install marker once no plugin task is left.
    pub(crate) fn plugin_catalog_settle(&mut self) {
        if self.ext.plugin_host.catalog.installing.is_some() && self.host.tasks.is_empty() {
            self.ext.plugin_host.catalog.installing = None;
        }
    }

    /// `/plugins catalog <list|add|remove|refresh|install> ...`
    pub(crate) fn plugin_catalog_command(&mut self, rest: &str) {
        let mut words = rest.split_whitespace();
        let action = words.next().unwrap_or("list");
        let args: Vec<&str> = words.collect();
        match action {
            "add" => {
                let (Some(name), Some(location)) = (args.first(), args.get(1)) else {
                    self.status = StatusMessage::error(tr("plugins.catalog.usage_add"));
                    return;
                };
                let source = CatalogSource {
                    name: (*name).to_owned(),
                    location: (*location).to_owned(),
                    key: args.get(2).map(|key| (*key).to_owned()),
                };
                match catalog::add_source(&self.host.data_dir, source) {
                    Ok(()) => {
                        self.plugin_catalog_refresh();
                        self.status = StatusMessage::info(tr_args(
                            "plugins.catalog.added",
                            &[("name", Arg::Str(name))],
                        ));
                    }
                    Err(err) => self.status = StatusMessage::error(err),
                }
            }
            "remove" => match args
                .first()
                .map(|name| catalog::remove_source(&self.host.data_dir, name))
            {
                Some(Ok(())) => {
                    self.plugin_catalog_refresh();
                    self.status = StatusMessage::info(tr("plugins.catalog.removed"));
                }
                Some(Err(err)) => self.status = StatusMessage::error(err),
                None => self.status = StatusMessage::error(tr("plugins.catalog.usage_remove")),
            },
            "refresh" => self.plugin_catalog_refresh(),
            "install" => {
                let Some(id) = args.first() else {
                    self.status = StatusMessage::error(tr("plugins.catalog.usage_install"));
                    return;
                };
                let owner = self
                    .ext
                    .plugin_host
                    .catalog
                    .loaded
                    .iter()
                    .find(|(_, result)| {
                        result
                            .as_ref()
                            .is_ok_and(|found| found.entries.iter().any(|entry| entry.id == *id))
                    })
                    .map(|(source, _)| source.name.clone());
                match owner {
                    Some(name) => self.plugin_catalog_install(&name, id),
                    None => {
                        self.status = StatusMessage::error(tr_args(
                            "plugins.catalog.unlisted",
                            &[("id", Arg::Str(id))],
                        ));
                    }
                }
            }
            _ => {
                let gallery = self.plugin_gallery("");
                let mut lines: Vec<String> =
                    gallery
                        .sources
                        .iter()
                        .map(|s| {
                            let detail = s
                                .error
                                .as_ref()
                                .map_or_else(String::new, |e| format!(" - {e}"));
                            tr_args(
                                "a11y_i18n.plural.plugins.catalog.line",
                                &[
                                    ("name", Arg::Str(&s.name)),
                                    (
                                        "trust",
                                        Arg::Str(&s.trust.clone().unwrap_or_else(|| {
                                            tr("plugins.catalog.not_loaded_state")
                                        })),
                                    ),
                                    ("count", Arg::Usize(s.plugins)),
                                    ("detail", Arg::Str(&detail)),
                                ],
                            )
                        })
                        .collect();
                if lines.is_empty() {
                    lines.push(tr("plugins.catalog.none"));
                }
                self.push_system(lines.join("\n"));
            }
        }
    }
}
