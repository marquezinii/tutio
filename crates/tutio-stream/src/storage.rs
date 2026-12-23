//! Where a torrent's files go on disk: names cleaned so a hostile torrent can't write outside
//! its folder or use names the system refuses.

use std::collections::HashSet;
use std::io::IoSlice;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use librqbit::file_info::FileInfo;
use librqbit::storage::filesystem::FilesystemStorageFactory;
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{ManagedTorrentShared, TorrentMetadata};

/// A torrent whose files can't be given safe names on this disk (see [`safe_paths`]).
#[derive(Debug)]
pub(crate) struct UnsafeTorrent;

impl std::fmt::Display for UnsafeTorrent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unsafe_torrent")
    }
}

impl std::error::Error for UnsafeTorrent {}

/// Characters a file name can't hold. Windows also refuses `<>:"|?*`, and a `:` there opens
/// an alternate data stream (or, as `C:`, a drive).
fn forbidden_char(c: char, windows: bool) -> bool {
    c.is_control()
        || matches!(c, '/' | '\\')
        || (windows && matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
}

/// Windows device names (`CON`, `nul.txt`, `COM1.mkv`…): opening one reaches the device, not
/// a file, whatever folder it is in and whatever extension follows.
fn reserved_on_windows(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let mut number = base.chars().skip(3);
    (base.starts_with("COM") || base.starts_with("LPT"))
        && number
            .next()
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'))
        && number.next().is_none()
}

/// Whether `name` can be one element of a path inside the cache: one plain name, nothing that
/// climbs out (`..`), starts elsewhere (`C:`, `\\server`, `/`) or means something else to the
/// system. On Windows, trailing dots and spaces are dropped by the system, so `a.` is `a`.
fn safe_element(name: &str, windows: bool) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.chars().any(|c| forbidden_char(c, windows))
        && !(windows && (name.ends_with(['.', ' ']) || reserved_on_windows(name)))
        && plain_on_this_system(Path::new(name), windows)
}

/// Whether this system reads `path` as plain names only. Asked only with this system's rules:
/// the tests check both rule sets on one machine, and `C:..` is a plain name on Android.
fn plain_on_this_system(path: &Path, windows: bool) -> bool {
    windows != cfg!(windows) || path.components().all(|c| matches!(c, Component::Normal(_)))
}

/// The longest name of a file or folder, in bytes: Android and Linux hold 255 (Windows as many
/// characters), and a repeated name still gets its number in front.
const LONGEST_NAME: usize = 240;

/// `name` cut to [`LONGEST_NAME`], keeping its extension: it says how to play the file.
fn shortened(name: &str) -> String {
    if name.len() <= LONGEST_NAME {
        return name.to_owned();
    }
    let extension = match name.rfind('.') {
        Some(at) if at > 0 && name.len() - at <= 16 => &name[at..],
        _ => "",
    };
    let mut end = LONGEST_NAME - extension.len();
    while !name.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{extension}", &name[..end])
}

/// A safe name for one element of a torrent's path: what the system can't hold becomes `_`,
/// and a name too long for it is cut. Torrents made on other systems legitimately use names
/// Windows refuses (`Movie: Part 2`), so names are cleaned rather than the torrent refused.
fn clean_element(name: &str, windows: bool) -> String {
    let mut clean: String = shortened(name)
        .chars()
        .map(|c| if forbidden_char(c, windows) { '_' } else { c })
        .collect();
    if windows {
        let kept = clean.trim_end_matches(['.', ' ']).len();
        clean.truncate(kept);
        if reserved_on_windows(&clean) {
            clean.insert(0, '_');
        }
    }
    if clean.is_empty() || clean == "." || clean == ".." {
        clean = "_".into();
    }
    clean
}

/// Where each file of a torrent goes, relative to its folder: every element cleaned, so no
/// name a torrent carries can point outside the folder. `files` holds each file's path
/// elements as the torrent has them (not librqbit's joined path: on Windows, joining `C:..`
/// drops what came before it) and whether it is padding (never written).
fn safe_paths(
    files: impl IntoIterator<Item = (Vec<String>, bool)>,
    windows: bool,
) -> std::result::Result<Vec<PathBuf>, UnsafeTorrent> {
    let mut taken = HashSet::new();
    let mut paths = Vec::new();
    for (idx, (elements, padding)) in files.into_iter().enumerate() {
        let mut parts: Vec<String> = elements.iter().map(|e| clean_element(e, windows)).collect();
        if parts.is_empty() {
            return Err(UnsafeTorrent);
        }
        // Two names cleaned into one (or, on Windows, differing only in case) would share a
        // file: the later one is renamed.
        let key = |parts: &[String]| {
            let joined = parts.join("/");
            if windows {
                joined.to_lowercase()
            } else {
                joined
            }
        };
        if !padding && !taken.insert(key(&parts)) {
            let last = parts.last_mut().expect("not empty");
            *last = format!("{idx}~{last}");
            if !taken.insert(key(&parts)) {
                return Err(UnsafeTorrent);
            }
        }
        // Cleaning makes these hold; checked again so a mistake above can't reach the disk.
        if !parts.iter().all(|p| safe_element(p, windows)) {
            return Err(UnsafeTorrent);
        }
        let path: PathBuf = parts.iter().collect();
        if !plain_on_this_system(&path, windows) {
            return Err(UnsafeTorrent);
        }
        paths.push(path);
    }
    Ok(paths)
}

/// librqbit's file storage behind [`safe_paths`]: every file is created, written and deleted
/// under its cleaned name, inside the torrent's folder, whatever the torrent calls it.
#[derive(Clone, Copy, Default)]
pub(crate) struct SafeStorageFactory;

impl StorageFactory for SafeStorageFactory {
    type Storage = SafeStorage;

    fn create(
        &self,
        shared: &ManagedTorrentShared,
        metadata: &TorrentMetadata,
    ) -> Result<SafeStorage> {
        let files = metadata
            .info
            .iter_file_details()
            .zip(&metadata.file_infos)
            .map(|(details, info)| (details.filename.to_vec(), info.attrs.padding));
        let paths = safe_paths(files, cfg!(windows))?;
        if paths.len() != metadata.file_infos.len() {
            bail!(UnsafeTorrent);
        }
        Ok(SafeStorage {
            inner: Box::new(FilesystemStorageFactory::default().create(shared, metadata)?),
            paths: Arc::new(paths),
            folders_cleared: AtomicBool::new(false),
        })
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.boxed()
    }
}

pub(crate) struct SafeStorage {
    inner: Box<dyn TorrentStorage>,
    /// By file index.
    paths: Arc<Vec<PathBuf>>,
    folders_cleared: AtomicBool,
}

impl TorrentStorage for SafeStorage {
    fn init(&mut self, shared: &ManagedTorrentShared, metadata: &TorrentMetadata) -> Result<()> {
        // librqbit's storage creates the files the metadata lists: hand it the cleaned names.
        let file_infos = metadata
            .file_infos
            .iter()
            .zip(self.paths.iter())
            .map(|(info, path)| FileInfo {
                relative_filename: path.clone(),
                ..info.clone()
            })
            .collect();
        let cleaned = TorrentMetadata {
            info: metadata.info.clone(),
            torrent_bytes: metadata.torrent_bytes.clone(),
            info_bytes: metadata.info_bytes.clone(),
            file_infos,
        };
        self.inner.init(shared, &cleaned)
    }

    fn pread_exact(&self, file_id: usize, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.inner.pread_exact(file_id, offset, buf)
    }

    fn pwrite_all(&self, file_id: usize, offset: u64, buf: &[u8]) -> Result<()> {
        self.inner.pwrite_all(file_id, offset, buf)
    }

    fn pwrite_all_vectored(
        &self,
        file_id: usize,
        offset: u64,
        bufs: [IoSlice<'_>; 2],
    ) -> Result<usize> {
        self.inner.pwrite_all_vectored(file_id, offset, bufs)
    }

    /// `filename` is the torrent's own path: the cleaned one is used instead.
    fn remove_file(&self, file_id: usize, _filename: &Path) -> Result<()> {
        let path = self.paths.get(file_id).context("no such file")?;
        self.inner.remove_file(file_id, path)
    }

    /// librqbit asks for the torrent's own folders (after deleting the files), then for the
    /// torrent's folder itself (`""`). The folders made from the cleaned names are removed
    /// instead, on the first call; the torrent's own are never touched.
    fn remove_directory_if_empty(&self, path: &Path) -> Result<()> {
        if !self.folders_cleared.swap(true, Ordering::Relaxed) {
            let mut folders: Vec<&Path> = self
                .paths
                .iter()
                .flat_map(|p| p.ancestors().skip(1))
                .filter(|p| !p.as_os_str().is_empty())
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            // Deepest first, so each one is empty when its turn comes.
            folders.sort_unstable_by_key(|p| std::cmp::Reverse(p.components().count()));
            for folder in folders {
                if let Err(e) = self.inner.remove_directory_if_empty(folder) {
                    tracing::debug!(?folder, error = %format!("{e:#}"), "folder left");
                }
            }
        }
        if path.as_os_str().is_empty() {
            self.inner.remove_directory_if_empty(path)
        } else {
            Ok(())
        }
    }

    fn ensure_file_length(&self, file_id: usize, length: u64) -> Result<()> {
        self.inner.ensure_file_length(file_id, length)
    }

    fn take(&self) -> Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(Self {
            inner: self.inner.take()?,
            paths: self.paths.clone(),
            folders_cleared: AtomicBool::new(self.folders_cleared.load(Ordering::Relaxed)),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adding_failed;

    #[test]
    fn tells_safe_path_elements_apart() {
        for windows in [false, true] {
            for name in ["movie.mkv", "Show S01", "x", "a b", ".hidden", "ação.mkv"] {
                assert!(safe_element(name, windows), "{name:?} on windows={windows}");
            }
            for name in [
                "", ".", "..", "a/b", "a\\b", "/etc", "\\\\srv", "nul\0", "tab\t",
            ] {
                assert!(
                    !safe_element(name, windows),
                    "{name:?} on windows={windows}"
                );
            }
        }
        // Escapes on Windows (a drive, an alternate data stream, a device, a name the system
        // shortens), plain names elsewhere.
        for name in [
            "C:..", "D:..", "C:lib", "x:y", "con", "CON", "Nul.txt", "com1.mkv", "LPT9", "COM¹",
            "conin$", "aux .txt", "foo.", "foo ", "a<b", "a|b", "what?", "*",
        ] {
            assert!(!safe_element(name, true), "{name:?} on Windows");
            assert!(safe_element(name, false), "{name:?} elsewhere");
        }
        for name in ["console.txt", "com10", "lpt", "nul-and-void", "CONTENT"] {
            assert!(safe_element(name, true), "{name:?} is no device");
        }
    }

    #[test]
    fn cleans_path_elements_into_safe_ones() {
        let nasty = [
            "C:..",
            "D:..",
            "C:lib",
            "x:y",
            "con",
            "Nul.txt",
            "COM1.mkv",
            "foo.",
            "foo .. ",
            "...",
            "..",
            ".",
            "",
            "a/b",
            "a\\b",
            "\\\\srv\\share",
            "/etc",
            "a\0b",
            "a<>|?*\"b",
            "movie.mkv",
        ];
        for windows in [false, true] {
            for name in nasty {
                let clean = clean_element(name, windows);
                assert!(safe_element(&clean, windows), "{name:?} -> {clean:?}");
            }
        }
        assert_eq!(clean_element("C:..", true), "C_");
        assert_eq!(
            clean_element("Movie: Part 2.mkv", true),
            "Movie_ Part 2.mkv"
        );
        assert_eq!(
            clean_element("Movie: Part 2.mkv", false),
            "Movie: Part 2.mkv"
        );
        assert_eq!(clean_element("con", true), "_con");
        assert_eq!(clean_element("Nul.txt", true), "_Nul.txt");
        assert_eq!(clean_element("Vol. 1.", true), "Vol. 1");
        assert_eq!(clean_element("a\\b", false), "a_b");
        assert_eq!(clean_element("..", false), "_");
        assert_eq!(clean_element("movie.mkv", true), "movie.mkv");
    }

    /// A name longer than the system's 255 bytes failed the whole torrent (Cyrillic and CJK
    /// titles get there at 85 to 127 characters).
    #[test]
    fn long_names_are_cut_and_keep_their_extension() {
        for windows in [false, true] {
            for letter in ["a", "é", "語", "🎬"] {
                let clean = clean_element(&format!("{}.mkv", letter.repeat(300)), windows);
                assert!(clean.len() <= LONGEST_NAME && clean.len() > 230, "{clean}");
                assert!(
                    clean.starts_with(letter) && clean.ends_with(".mkv"),
                    "{clean}"
                );
                assert!(safe_element(&clean, windows));
            }
            // No extension to keep: a dot far from the end is part of the name.
            let folder = clean_element(&format!("Vol. {}", "b".repeat(300)), windows);
            assert_eq!(folder.len(), LONGEST_NAME);
            let edge = "c".repeat(LONGEST_NAME);
            assert_eq!(clean_element(&edge, windows), edge);
        }
        // Two long names alike up to the cut are still two files.
        let long = |end: &str| elements(&[&format!("{}{end}.mkv", "語".repeat(120))]);
        let paths = safe_paths([long("1"), long("2")], false).unwrap();
        assert_ne!(paths[0], paths[1]);
        assert!(paths.iter().all(|p| p.as_os_str().len() <= 255));
    }

    fn elements(parts: &[&str]) -> (Vec<String>, bool) {
        (parts.iter().map(|p| p.to_string()).collect(), false)
    }

    /// The file lists from the report: each one used to resolve outside the cache on Windows.
    #[test]
    fn torrent_paths_stay_in_their_folder() {
        for windows in [false, true] {
            let paths = safe_paths(
                [
                    elements(&["C:..", "Programs", "victim", "x.dll"]),
                    elements(&["C:lib", "libmpv-2.dll"]),
                    elements(&["D:..", "x"]),
                    elements(&["Show", "S01E01.mkv"]),
                ],
                windows,
            )
            .unwrap();
            // Joined the way librqbit joins them, on the system these rules are for.
            if windows == cfg!(windows) {
                for path in &paths {
                    assert!(path.components().all(|c| matches!(c, Component::Normal(_))));
                    let base = Path::new("cache").join("folder");
                    assert!(base.join(path).starts_with(&base), "{path:?}");
                }
            }
            assert_eq!(paths[3], Path::new("Show").join("S01E01.mkv"));
        }
        let paths = safe_paths([elements(&["C:..", "x.dll"])], true).unwrap();
        assert_eq!(paths[0], Path::new("C_").join("x.dll"));
    }

    #[test]
    fn names_cleaned_into_one_stay_apart() {
        let paths = safe_paths(
            [
                elements(&["a:b.mkv"]),
                elements(&["a_b.mkv"]),
                elements(&["A_B.MKV"]),
                (vec![".pad".into(), "16".into()], true),
                (vec![".pad".into(), "16".into()], true),
            ],
            true,
        )
        .unwrap();
        assert_eq!(paths[0], Path::new("a_b.mkv"));
        assert_eq!(paths[1], Path::new("1~a_b.mkv"));
        assert_eq!(paths[2], Path::new("2~A_B.MKV"));
        // Padding is never written: the same name twice is fine.
        assert_eq!(paths[3], paths[4]);
        // Only the case differs: two files elsewhere, one on Windows.
        let paths = safe_paths([elements(&["a.mkv"]), elements(&["A.mkv"])], false).unwrap();
        assert_eq!(paths[1], Path::new("A.mkv"));
        assert!(safe_paths([(vec![], false)], true).is_err());
    }

    #[test]
    fn unsafe_torrents_get_a_stable_code() {
        let unsafe_add = anyhow::Error::new(UnsafeTorrent).context("creating storage");
        assert_eq!(format!("{:#}", adding_failed(unsafe_add)), "unsafe_torrent");
        let other = adding_failed(anyhow::anyhow!("disk full"));
        assert_eq!(format!("{other:#}"), "adding torrent: disk full");
    }
}
