//! What the records of a plugin are kept under. Two plugins may share an id (one of the user, one
//! of a repository), and what the user said about one is never about the other.

use serde_json::{Map, Value, json};
use std::fmt;
use std::path::{Path, PathBuf};

/// Format of the files that hold records by [`PluginKey`]. Files without a number are from before:
/// an object with the plugin id alone as the key.
const VERSION: u64 = 2;

/// Where a plugin comes from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    /// `<data>/plugins`.
    Data,
    /// A folder of `<data>/plugins/dev-paths.json`.
    Dev,
    /// `.lumen/plugins` of the repository at this canonical path.
    Repo(PathBuf),
    /// The record is from before origins were kept and does not tell.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PluginKey {
    pub origin: Origin,
    pub id: String,
}

impl PluginKey {
    /// `source` is [`Plugin::source`](super::Plugin::source); `repo` counts for `"repo"` only.
    pub(crate) fn new(source: &str, repo: &Path, id: &str) -> Self {
        let origin = match source {
            "repo" => Origin::Repo(as_kept(repo)),
            "dev" => Origin::Dev,
            _ => Origin::Data,
        };
        Self {
            origin,
            id: id.to_owned(),
        }
    }

    /// The plugin `id` of the data folder.
    #[must_use]
    pub fn data(id: &str) -> Self {
        Self::new("local", Path::new(""), id)
    }

    pub(crate) fn unknown(&self) -> Self {
        Self {
            origin: Origin::Unknown,
            id: self.id.clone(),
        }
    }

    fn from_fields(entry: &Map<String, Value>) -> Option<Self> {
        let text = |name: &str| entry.get(name).and_then(Value::as_str);
        let origin = match (text("source"), text("repo")) {
            (Some("repo"), Some(repo)) => Origin::Repo(PathBuf::from(repo)),
            (Some("local"), None) => Origin::Data,
            (Some("dev"), None) => Origin::Dev,
            (None, None) => Origin::Unknown,
            _ => return None,
        };
        Some(Self {
            origin,
            id: text("id")?.to_owned(),
        })
    }

    fn to_fields(&self) -> Map<String, Value> {
        let mut fields = Map::new();
        let source = match &self.origin {
            Origin::Data => Some("local"),
            Origin::Dev => Some("dev"),
            Origin::Repo(repo) => {
                fields.insert("repo".to_owned(), json!(repo.to_string_lossy()));
                Some("repo")
            }
            Origin::Unknown => None,
        };
        if let Some(source) = source {
            fields.insert("source".to_owned(), json!(source));
        }
        fields.insert("id".to_owned(), json!(self.id));
        fields
    }

    /// Whether this is the plugin of the repository at `root`.
    pub(crate) fn is_of(&self, root: &Path) -> bool {
        matches!(&self.origin, Origin::Repo(repo) if *repo == as_kept(root))
    }
}

/// A path the way the records can hold it.
fn as_kept(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().into_owned())
}

/// The name that tells this plugin from every other one, as [`named`](super::named) takes it.
impl fmt::Display for PluginKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.origin {
            Origin::Data => write!(f, "local:{}", self.id),
            Origin::Dev => write!(f, "dev:{}", self.id),
            Origin::Repo(repo) => write!(f, "repo:{}:{}", repo.display(), self.id),
            Origin::Unknown => f.write_str(&self.id),
        }
    }
}

/// One record of a file: its key, `None` when that cannot be read, and its fields.
pub(crate) type Entry = (Option<PluginKey>, Map<String, Value>);

/// The records of a file; `None` for a file that is not one of these.
pub(crate) fn entries(file: Value) -> Option<Vec<Entry>> {
    let Value::Object(mut file) = file else {
        return None;
    };
    let Some(version) = file.get("version").and_then(Value::as_u64) else {
        let old = file.into_iter().map(|(id, entry)| {
            let key = PluginKey {
                origin: Origin::Unknown,
                id,
            };
            match entry {
                Value::Object(fields) => (Some(key), fields),
                _ => (None, Map::new()),
            }
        });
        return Some(old.collect());
    };
    let Some(Value::Array(list)) = file.remove("plugins").filter(|_| version == VERSION) else {
        return None;
    };
    let fields = |entry| match entry {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
    Some(
        list.into_iter()
            .map(fields)
            .map(|fields| (PluginKey::from_fields(&fields), fields))
            .collect(),
    )
}

/// The file that holds `records`.
pub(crate) fn file<'a>(records: impl Iterator<Item = (&'a PluginKey, Value)>) -> Value {
    let list: Vec<Value> = records
        .map(|(key, record)| {
            let mut fields = key.to_fields();
            if let Value::Object(record) = record {
                fields.extend(record);
            }
            Value::Object(fields)
        })
        .collect();
    json!({"version": VERSION, "plugins": list})
}
