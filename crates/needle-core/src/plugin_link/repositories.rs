//! Repository indexes are passive bookmarks. Only a selected entry goes through the
//! regular plugin review, hash verification and permission flow.
use super::*;
use reqwest::Url;

#[derive(Clone, Debug, Deserialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub url: String,
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub description: String,
    pub mark: Option<String>,
    #[serde(skip)]
    pub installed: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Repository {
    needle_repository: u64,
    pub name: String,
    #[serde(skip)]
    pub link: String,
    pub plugins: Vec<Entry>,
}

fn parse(url: &Url, bytes: &[u8]) -> Result<Repository> {
    let mut repo: Repository =
        serde_json::from_slice(bytes).context("Invalid Needle repository")?;
    if repo.needle_repository != 1 || repo.name.trim().is_empty() || repo.plugins.len() > 512 {
        bail!("Expected a named version 1 repository with at most 512 plugins")
    }
    repo.link = url.to_string();
    let mut ids = BTreeSet::new();
    for item in &mut repo.plugins {
        if !valid_id(&item.id)
            || bundled(&item.id)
            || !ids.insert(item.id.clone())
            || item.name.trim().is_empty()
            || item.version.trim().is_empty()
            || item.url.trim().is_empty()
        {
            bail!("Invalid or duplicate repository entry: {}", item.id)
        }
        let child = url.join(&item.url)?;
        if !matches!(child.scheme(), "http" | "https")
            || child == *url
            || (url.scheme() == "https" && child.scheme() != "https")
            || child.password().is_some()
            || !child.username().is_empty()
        {
            bail!("Invalid plugin link for {}", item.name)
        }
        if Url::parse(&item.url).is_err() {
            item.url = child.to_string();
        }
        item.mark = item
            .mark
            .take()
            .filter(|m| crate::catalogue::valid_mark(m).is_ok());
    }
    Ok(repo)
}

fn path(folder: &Path, url: &Url) -> PathBuf {
    folder.join(format!(".repo-{}.json", sha256(url.as_str().as_bytes())))
}

#[derive(Serialize, Deserialize)]
struct Saved {
    url: String,
    index: String,
}

fn save(folder: &Path, url: &Url, bytes: &[u8]) -> Result<()> {
    parse(url, bytes)?;
    let saved = Saved {
        url: url.to_string(),
        index: std::str::from_utf8(bytes)?.to_owned(),
    };
    let dest = path(folder, url);
    let temp = dest.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let result = std::fs::write(&temp, serde_json::to_vec(&saved)?)
        .and_then(|_| std::fs::rename(&temp, dest));
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    Ok(result?)
}

/// A pasted URL can be either format. Refresh never follows a change to a plugin;
/// a selected plugin never silently subscribes the listener to another index.
pub fn open(
    folder: &Path,
    link: &str,
    expected: Option<&str>,
    refresh: bool,
) -> Result<Option<Offer>> {
    std::fs::create_dir_all(folder)?;
    let (url, bytes) = download(link)?;
    if refresh
        || (expected.is_none()
            && serde_json::from_slice::<serde_json::Value>(&bytes).is_ok_and(|json| {
                json.get("needle_repository").is_some() && json.get("needle_plugin").is_none()
            }))
    {
        save(folder, &url, &bytes)?;
        return Ok(None);
    }
    inspect(folder, link, url, &bytes, expected).map(Some)
}

pub fn remove(folder: &Path, link: &str) -> Result<()> {
    Ok(std::fs::remove_file(path(folder, &Url::parse(link)?))?)
}

/// First show linked installs, even if the original index went away.
pub fn list(folder: &Path) -> Vec<Repository> {
    let mut repos = vec![];
    let mut installed = vec![];
    for (dir, r) in linked(folder) {
        let Some(id) = dir
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| valid_id(s) && !bundled(s))
        else {
            continue;
        };
        let manifest: Option<Manifest> = std::fs::read_to_string(dir.join("plugin.toml"))
            .ok()
            .and_then(|s| toml::from_str(&s).ok());
        installed.push(Entry {
            id: id.to_owned(),
            name: manifest
                .as_ref()
                .map_or_else(|| id.to_owned(), |m| m.name.clone()),
            author: manifest
                .as_ref()
                .map(|m| m.author.clone())
                .unwrap_or_default(),
            description: manifest
                .as_ref()
                .map(|m| m.description.clone())
                .unwrap_or_default(),
            mark: manifest
                .and_then(|m| m.mark)
                .filter(|m| crate::catalogue::valid_mark(m).is_ok()),
            url: r.link,
            version: r.version.clone(),
            installed: Some(r.version),
        });
    }
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = file.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with(".repo-") || !name.ends_with(".json") {
            continue;
        }
        let Some(saved) = std::fs::read(file.path())
            .ok()
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
        else {
            continue;
        };
        let Ok(url) = Url::parse(&saved.url) else {
            continue;
        };
        let Ok(mut repo) = parse(&url, saved.index.as_bytes()) else {
            continue;
        };
        for entry in &mut repo.plugins {
            entry.installed = installed
                .iter()
                .find(|i| i.id == entry.id && i.url == entry.url)
                .map(|i| i.version.clone());
        }
        repos.push(repo)
    }
    repos.sort_by(|a, b| (&a.name, &a.link).cmp(&(&b.name, &b.link)));
    if !installed.is_empty() {
        repos.insert(
            0,
            Repository {
                needle_repository: 1,
                name: "Installed from links".into(),
                link: String::new(),
                plugins: installed,
            },
        );
    }
    repos
}

/// Only an explicitly confirmed installation from this exact URL may be removed.
pub fn uninstall(folder: &Path, id: &str, link: &str) -> Result<()> {
    let _guard = FILES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = folder.join(id);
    if !valid_id(id)
        || bundled(id)
        || !dir.symlink_metadata()?.is_dir()
        || record(&dir).is_none_or(|r| r.link != link)
    {
        bail!("This is not the linked plugin you selected")
    }
    std::fs::remove_dir_all(dir)?;
    WAITING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|o| o.id != id);
    PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|_, (o, _)| o.id != id);
    Ok(())
}
