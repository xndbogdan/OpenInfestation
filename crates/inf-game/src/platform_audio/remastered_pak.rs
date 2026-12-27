//! `Remastered.pak`, the sounds the port adds ([the plan](../../../../docs/rt-plans/atmosphere.md#the-sounds-on-disk-remasteredpak)):
//! a header, an index of named entries and the files as they are: Ogg
//! Vorbis at the mixer's 44.1 kHz, and `credits.txt`. Our own archive, not
//! an OVL, so nothing takes it for retail data. `scripts/build-remastered-pak.py`
//! builds it from the player's own sounds through a manifest; the sounds never
//! enter git.
//!
//! Little-endian: the magic `INFPAK1\0`, a u32 version (1), the manifest's
//! name (u32 length, UTF-8), a u32 entry count, then each entry's name (u16
//! length, UTF-8), u64 offset from the file's start, u64 length and SHA-256.
//!
//! Release builds may embed the pack in the executable (`INF_REMASTERED_PAK`
//! at build time); other builds read `Remastered.pak` beside the game data or
//! the executable.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha2::{Digest, Sha256};
use thiserror::Error;

/// The marker at the start of a sound pack file.
pub const MAGIC: &[u8; 8] = b"INFPAK1\0";
/// The sound pack format version.
pub const VERSION: u32 = 1;

/// Everything that can go wrong while reading the sound pack.
#[derive(Debug, Error)]
pub enum PakError {
    /// The pack could not be read.
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The file is not a sound pack.
    #[error("{0}: not a Remastered.pak (bad magic or version)")]
    Format(PathBuf),
    /// The pack's index is invalid.
    #[error("{0}: its index runs past the file")]
    Index(PathBuf),
    /// A named sound is not in the pack.
    #[error("Remastered.pak has no {0}")]
    Missing(String),
    /// A sound's checksum does not match.
    #[error("Remastered.pak's {0} does not match its checksum")]
    Checksum(String),
    /// A sound could not be decoded.
    #[error("Remastered.pak's {name}: {reason}")]
    Decode { name: String, reason: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    offset: u64,
    length: u64,
    sha256: [u8; 32],
}

/// Where an opened pak's bytes come from.
#[derive(Clone, Debug)]
enum Storage {
    File(PathBuf),
    Embedded(&'static [u8]),
}

impl Storage {
    fn label(&self) -> PathBuf {
        match self {
            Self::File(path) => path.clone(),
            Self::Embedded(_) => PathBuf::from("built-in Remastered.pak"),
        }
    }
}

/// An opened pak: its index; the files are read when asked for.
#[derive(Clone, Debug)]
pub struct RemasteredPak {
    storage: Storage,
    manifest: String,
    entries: BTreeMap<String, Entry>,
}

#[cfg(embedded_remastered_pak)]
static EMBEDDED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/Remastered.pak"));

/// The pack built into this executable, on release builds that asked for one.
fn embedded_bytes() -> Option<&'static [u8]> {
    #[cfg(embedded_remastered_pak)]
    {
        Some(EMBEDDED)
    }
    #[cfg(not(embedded_remastered_pak))]
    {
        None
    }
}

/// A sound decoded for the mixer: 16-bit frames at 44.1 kHz, interleaved
/// when stereo.
#[derive(Debug, PartialEq)]
pub struct DecodedSound {
    pub channels: u8,
    pub samples: Vec<i16>,
}

impl DecodedSound {
    /// The number of audio frames in the sound.
    pub fn frames(&self) -> usize {
        self.samples.len() / usize::from(self.channels.max(1))
    }
}

/// The index read in order.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
    path: &'a Path,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], PakError> {
        let slice = self
            .bytes
            .get(self.at..self.at + count)
            .ok_or_else(|| PakError::Index(self.path.into()))?;
        self.at += count;
        Ok(slice)
    }
}

/// Where an external `Remastered.pak` is: beside the game's data, else beside
/// the executable, for builds that do not embed one.
pub fn locate(data_root: &Path) -> std::path::PathBuf {
    let beside_data = data_root.join("Remastered.pak");
    if beside_data.is_file() {
        return beside_data;
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|folder| folder.join("Remastered.pak")))
        .filter(|path| path.is_file())
        .unwrap_or(beside_data)
}

/// The pack the game should use: the built-in one when this build has one,
/// else `Remastered.pak` beside the data or executable when present.
pub fn load(data_root: &Path) -> Option<Result<RemasteredPak, PakError>> {
    if let Some(bytes) = embedded_bytes() {
        return Some(RemasteredPak::parse(
            Storage::Embedded(bytes),
            bytes,
            bytes.len() as u64,
        ));
    }
    let path = locate(data_root);
    path.is_file().then(|| RemasteredPak::open(&path))
}

impl RemasteredPak {
    /// Opens a sound pack file.
    pub fn open(path: &Path) -> Result<Self, PakError> {
        let io = |source| PakError::Io {
            path: path.into(),
            source,
        };
        let mut file = File::open(path).map_err(io)?;
        let size = file.metadata().map_err(io)?.len();
        let mut bytes = Vec::new();
        // The index sits at the front; it is small next to the sounds.
        let head = size.min(1 << 20);
        file.by_ref()
            .take(head)
            .read_to_end(&mut bytes)
            .map_err(io)?;
        Self::parse(Storage::File(path.to_path_buf()), &bytes, size)
    }

    /// Reads a pack's index from `bytes` (the front of the file, or the whole
    /// embedded pack); `size` is the length of the whole source.
    fn parse(storage: Storage, bytes: &[u8], size: u64) -> Result<Self, PakError> {
        let label = storage.label();
        let path = label.as_path();
        let mut index = Cursor { bytes, at: 0, path };
        if index.take(8)? != MAGIC {
            return Err(PakError::Format(label));
        }
        let u32_at = |slice: &[u8]| u32::from_le_bytes(slice.try_into().expect("four bytes"));
        let u64_at = |slice: &[u8]| u64::from_le_bytes(slice.try_into().expect("eight bytes"));
        if u32_at(index.take(4)?) != VERSION {
            return Err(PakError::Format(label));
        }
        let length = u32_at(index.take(4)?) as usize;
        let manifest = String::from_utf8_lossy(index.take(length)?).into_owned();
        let count = u32_at(index.take(4)?) as usize;
        let mut entries = BTreeMap::new();
        for _ in 0..count {
            let length = usize::from(u16::from_le_bytes(
                index.take(2)?.try_into().expect("two bytes"),
            ));
            let name = String::from_utf8_lossy(index.take(length)?).into_owned();
            let offset = u64_at(index.take(8)?);
            let length = u64_at(index.take(8)?);
            let sha256: [u8; 32] = index.take(32)?.try_into().expect("32 bytes");
            if offset.checked_add(length).is_none_or(|end| end > size) {
                return Err(PakError::Index(label));
            }
            entries.insert(
                name,
                Entry {
                    offset,
                    length,
                    sha256,
                },
            );
        }
        Ok(Self {
            storage,
            manifest,
            entries,
        })
    }

    /// Whether this is the executable's built-in pack.
    pub fn is_embedded(&self) -> bool {
        matches!(self.storage, Storage::Embedded(_))
    }

    /// The manifest the pak was built from.
    /// How many files the pak holds (its sounds and their credits).
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True if the pack holds no sounds.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The pack's list of contents.
    pub fn manifest(&self) -> &str {
        &self.manifest
    }

    /// True if the pack holds a sound of this name.
    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// Entry `name`'s bytes, checked against the index.
    pub fn read(&self, name: &str) -> Result<Vec<u8>, PakError> {
        let entry = self
            .entries
            .get(name)
            .ok_or_else(|| PakError::Missing(name.into()))?;
        let bytes = match &self.storage {
            Storage::File(path) => {
                let io = |source| PakError::Io {
                    path: path.clone(),
                    source,
                };
                let mut file = File::open(path).map_err(io)?;
                file.seek(SeekFrom::Start(entry.offset)).map_err(io)?;
                let mut bytes = vec![0; entry.length as usize];
                file.read_exact(&mut bytes).map_err(io)?;
                bytes
            }
            Storage::Embedded(pak) => {
                let start = entry.offset as usize;
                let end = start + entry.length as usize;
                pak.get(start..end)
                    .ok_or_else(|| PakError::Index(self.storage.label()))?
                    .to_vec()
            }
        };
        if <[u8; 32]>::from(Sha256::digest(&bytes)) != entry.sha256 {
            return Err(PakError::Checksum(name.into()));
        }
        Ok(bytes)
    }

    /// Entry `name` decoded: Ogg Vorbis at 44.1 kHz, mono or stereo.
    pub fn decode(&self, name: &str) -> Result<Arc<DecodedSound>, PakError> {
        let bytes = self.read(name)?;
        let fault = |reason: String| PakError::Decode {
            name: name.into(),
            reason,
        };
        let mut reader = lewton::inside_ogg::OggStreamReader::new(std::io::Cursor::new(bytes))
            .map_err(|error| fault(error.to_string()))?;
        let channels = reader.ident_hdr.audio_channels;
        if reader.ident_hdr.audio_sample_rate != super::OUTPUT_RATE || !(1..=2).contains(&channels)
        {
            return Err(fault(format!(
                "{} channels at {} Hz, not mono or stereo at {}",
                channels,
                reader.ident_hdr.audio_sample_rate,
                super::OUTPUT_RATE
            )));
        }
        let mut samples = Vec::new();
        while let Some(packet) = reader
            .read_dec_packet_itl()
            .map_err(|error| fault(error.to_string()))?
        {
            samples.extend(packet);
        }
        Ok(Arc::new(DecodedSound { channels, samples }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pak as the builder writes it.
    fn sample_pak() -> Vec<u8> {
        let files: [(&str, &[u8]); 2] = [("credits.txt", b"thanks"), ("beds/a.ogg", b"OggS....")];
        let manifest = b"manifest v1";
        let mut index = Vec::new();
        let header = 8 + 4 + 4 + manifest.len() + 4;
        let index_size: usize = files
            .iter()
            .map(|(name, _)| 2 + name.len() + 8 + 8 + 32)
            .sum();
        let mut offset = (header + index_size) as u64;
        for (name, bytes) in files {
            index.extend((name.len() as u16).to_le_bytes());
            index.extend(name.as_bytes());
            index.extend(offset.to_le_bytes());
            index.extend((bytes.len() as u64).to_le_bytes());
            index.extend(Sha256::digest(bytes));
            offset += bytes.len() as u64;
        }
        let mut pak = Vec::new();
        pak.extend(MAGIC);
        pak.extend(VERSION.to_le_bytes());
        pak.extend((manifest.len() as u32).to_le_bytes());
        pak.extend(manifest);
        pak.extend((files.len() as u32).to_le_bytes());
        pak.extend(index);
        for (_, bytes) in files {
            pak.extend(bytes);
        }
        pak
    }

    /// A pak as the builder writes it, its index read back and an entry
    /// checked against its checksum.
    #[test]
    fn a_pak_reads_back_its_index_and_checks_its_files() {
        let folder = std::env::temp_dir().join(format!("remastered-pak-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("Remastered.pak");
        let mut pak = sample_pak();
        std::fs::write(&path, &pak).unwrap();
        let opened = RemasteredPak::open(&path).unwrap();
        assert_eq!(opened.manifest(), "manifest v1");
        assert!(!opened.is_embedded());
        assert!(opened.contains("beds/a.ogg"));
        assert_eq!(opened.read("credits.txt").unwrap(), b"thanks");
        assert!(matches!(opened.read("nothing"), Err(PakError::Missing(_))));
        // A changed byte fails its checksum.
        let last = pak.len() - 1;
        pak[last] ^= 1;
        std::fs::write(&path, &pak).unwrap();
        assert!(matches!(
            RemasteredPak::open(&path).unwrap().read("beds/a.ogg"),
            Err(PakError::Checksum(_))
        ));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// A pak built into the executable reads its entries from memory.
    #[test]
    fn an_embedded_pak_reads_its_entries_from_memory() {
        let pak: &'static [u8] = Box::leak(sample_pak().into_boxed_slice());
        let opened = RemasteredPak::parse(Storage::Embedded(pak), pak, pak.len() as u64).unwrap();
        assert!(opened.is_embedded());
        assert_eq!(opened.len(), 2);
        assert_eq!(opened.manifest(), "manifest v1");
        assert_eq!(opened.read("credits.txt").unwrap(), b"thanks");
        assert!(matches!(opened.read("nothing"), Err(PakError::Missing(_))));
    }

    /// A build given `INF_REMASTERED_PAK` uses it even with no file beside
    /// the data.
    #[cfg(embedded_remastered_pak)]
    #[test]
    fn the_built_in_pak_loads_without_a_file_beside_the_data() {
        let opened = load(Path::new("a data root with no pak")).unwrap().unwrap();
        assert!(opened.is_embedded());
        assert!(opened.len() > 0);
        assert!(opened.contains("credits.txt"));
    }
}
