//! The window as PNG files for the title and test scenes ([`crate::scene`]).
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use zlib_rs::crc32::crc32;

use super::{frames, screen::Shot as PhotoFrame};

#[path = "../../../../../crates/larp-gpu/src/primitive/half.rs"]
mod half;
use half::half_to_f32;
#[path = "../../../../../crates/larp-gpu/src/capture/photo/shared.rs"]
mod photo;

pub(crate) fn claim_photo() -> Option<std::sync::mpsc::Sender<PhotoFrame>> {
    photo::PHOTOS.take()
}

/// The presenter delivers a completed readback. The requester converts and compresses it.
pub(crate) fn capture_png() -> std::io::Result<(u64, Vec<u8>)> {
    let (id, receive) = photo::PHOTOS.request()?;
    let frame = photo::PHOTOS.wait(id, receive, photo::PRESENT_TIMEOUT)?;
    Ok((id, photo_png(&frame)?))
}

fn photo_png(frame: &PhotoFrame) -> std::io::Result<Vec<u8>> {
    use std::io::Error;
    let [width, height] = frame.size.map(|n| n as usize);
    let stride = photo::pixel_size(frame.format)?;
    let row = width.checked_mul(stride).ok_or_else(|| Error::other("photo width overflow"))?;
    let end = height.checked_sub(1).and_then(|n| n.checked_mul(frame.pitch)).and_then(|at| at.checked_add(row));
    if row == 0 || frame.pitch < row || end.is_none_or(|end| end > frame.rows.len()) {
        return Err(Error::other("incomplete photo readback"));
    }
    let pq = (frame.white > 0.0).then(|| photo::pq_table(frame.white));
    let mut rgb = Vec::with_capacity(width * height * 3);
    for bytes in frame.rows.chunks(frame.pitch).take(height) {
        for pixel in bytes[..row].chunks_exact(stride) {
            rgb.extend_from_slice(&photo::photo_pixel(frame.format, pixel, pq.as_ref()));
        }
    }
    png(frame.size, &rgb)
}

/// So many frames later than it was asked for a picture is taken: the ones before are on their way, without what the engine does now.
const LATER: u64 = 3;

struct Wish {
    path: PathBuf,
    /// The first frame it may be of.
    from: u64,
    taken: bool,
    done: Option<Result<(), String>>,
}

static WISHES: Mutex<Vec<Wish>> = Mutex::new(Vec::new());

fn wishes() -> MutexGuard<'static, Vec<Wish>> {
    WISHES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Wants the window's picture as it will be a few frames from now, as the file `path`. Which frame that is. (Asked for the same file again, the wish
/// before is forgotten.)
pub fn want(path: &Path) -> u64 {
    let from = frames::so_far() + LATER;
    let mut all = wishes();
    all.retain(|w| w.path != path);
    all.push(Wish { path: path.to_owned(), from, taken: false, done: None });
    from
}

/// How it went with the picture for `path`: said once, and nothing before the file is written.
pub fn there(path: &Path) -> Option<Result<(), String>> {
    let mut all = wishes();
    let i = all.iter().position(|w| w.path == path && w.done.is_some())?;
    all.remove(i).done
}

/// Whether somebody waits for frame `n`.
pub(super) fn wanted(n: u64) -> bool {
    wishes().iter().any(|w| !w.taken && w.from <= n)
}

/// Frame `n`: its size and its texels (red, green, blue), or why there is none of it.
pub(super) fn give(n: u64, picture: Result<([u32; 2], Vec<u8>), String>) {
    let paths: Vec<_> = {
        let mut all = wishes();
        all.iter_mut().filter(|w| !w.taken && w.from <= n).map(|w| (w.taken = true, w.path.clone()).1).collect()
    };
    // (Packing it takes longer than a frame.)
    let write = move || {
        let file = picture.and_then(|(size, texels)| png(size, &texels).map_err(|e| e.to_string()));
        for path in paths {
            let done = file.as_ref().map_err(Clone::clone).and_then(|file| std::fs::write(&path, file).map_err(|e| e.to_string()));
            if let Some(w) = wishes().iter_mut().find(|w| w.path == path && w.taken) {
                w.done = Some(done);
            }
        }
    };
    // (Without a thread nobody hears of it, and who waits gives up by itself.)
    if let Err(e) = std::thread::Builder::new().name("pc-picture".into()).spawn(write) {
        tracing::warn!("PC renderer: a picture of the window: {e}");
    }
}

/// A picture of eight bits a colour as a PNG file.
fn png([width, height]: [u32; 2], texels: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut rows = Vec::with_capacity(texels.len() + height as usize);
    for row in texels.chunks_exact(3 * width.max(1) as usize) {
        // (No row is told by the one above it.)
        rows.push(0);
        rows.extend_from_slice(row);
    }
    let mut packed = vec![0; zlib_rs::compress_bound(rows.len())];
    let (packed, code) = zlib_rs::compress_slice(&mut packed, &rows, zlib_rs::DeflateConfig::new(3));
    if code != zlib_rs::ReturnCode::Ok || packed.len() > u32::MAX as usize {
        return Err(std::io::Error::other("cannot compress the picture"));
    }
    let head = [&width.to_be_bytes()[..], &height.to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, data) in [(b"IHDR", &head[..]), (b"IDAT", packed), (b"IEND", &[])] {
        file.extend((data.len() as u32).to_be_bytes());
        let from = file.len();
        file.extend(name);
        file.extend(data);
        let sum = crc32(0, &file[from..]);
        file.extend(sum.to_be_bytes());
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    fn pixels(file: &[u8]) -> Vec<u8> {
        let len = u32::from_be_bytes(file[33..37].try_into().unwrap()) as usize;
        let mut rows = [0; 64];
        let (data, code) = zlib_rs::decompress_slice(&mut rows, &file[41..41 + len], Default::default());
        assert_eq!(code, zlib_rs::ReturnCode::Ok);
        data.to_vec()
    }

    #[test]
    fn photo_rows_honor_the_last_short_pitch_and_reject_invalid_extents() {
        let mut shot = PhotoFrame {
            size: [1, 2], format: DXGI_FORMAT_B8G8R8A8_UNORM, pitch: 8,
            rows: vec![3, 2, 1, 255, 99, 99, 99, 99, 6, 5, 4, 255], white: 0.0,
        };
        assert_eq!(pixels(&photo_png(&shot).unwrap()), [0, 1, 2, 3, 0, 4, 5, 6]);
        shot.rows.pop();
        assert!(photo_png(&shot).is_err());
        for pitch in [0, 3, usize::MAX] {
            shot.pitch = pitch;
            assert!(photo_png(&shot).is_err());
        }
        shot.size = [1, 0];
        assert!(photo_png(&shot).is_err());
    }

    #[test]
    fn photo_colors_match_normal_for_half_float_and_hdr10() {
        let mut shot = PhotoFrame {
            size: [1, 1], format: DXGI_FORMAT_R16G16B16A16_FLOAT, pitch: 8,
            rows: vec![0, 0x3c, 0, 0x38, 0, 0, 0, 0x3c], white: 0.0,
        };
        assert_eq!(pixels(&photo_png(&shot).unwrap()), [0, 255, 128, 0]);
        shot.format = DXGI_FORMAT_R10G10B10A2_UNORM;
        shot.rows = (520u32 | 520 << 10 | 520 << 20).to_le_bytes().to_vec();
        shot.white = 100.0;
        assert_eq!(pixels(&photo_png(&shot).unwrap()), [0, 241, 241, 241]);
        shot.format = DXGI_FORMAT_UNKNOWN;
        assert!(photo_png(&shot).is_err());
    }

    #[test]
    fn an_abandoned_photo_cannot_fill_a_retry() {
        use std::time::Duration;
        let requests = photo::PhotoRequests::new();
        let (old, first) = requests.request().unwrap();
        assert!(requests.request().is_err());
        let late = requests.take().unwrap();
        let (id, next) = requests.request().unwrap();
        assert!(requests.wait(old, first, Duration::ZERO).is_err());
        let frame = PhotoFrame { size: [1, 1], format: DXGI_FORMAT_R8G8B8A8_UNORM, pitch: 4, rows: vec![4; 4], white: 0.0 };
        assert!(late.send(frame.clone()).is_err());
        assert!(requests.take().unwrap().send(frame).is_ok());
        assert_eq!(requests.wait(id, next, Duration::ZERO).unwrap().rows, [4; 4]);
    }

    #[test]
    fn a_picture_is_written_for_who_asked_and_told_once() {
        let folder = std::env::temp_dir().join(format!("hustler-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (one, two, nowhere) = (folder.join("one.png"), folder.join("two.png"), folder.join("no such folder").join("three.png"));
        let from = want(&one);
        assert_eq!((want(&two), want(&nowhere)), (from, from));
        assert!(!wanted(from - 1) && wanted(from) && wanted(from + 9));
        let texels: Vec<u8> = (0..3 * 5 * 4).map(|i| i * 4).collect();
        give(from - 1, Err("nobody waits for this one".into()));
        give(from + 1, Ok(([5, 4], texels.clone())));
        assert!(!wanted(from + 9), "it is taken once");
        let wait = |path: &Path| (0..2000).find_map(|_| there(path).or_else(|| (std::thread::sleep(std::time::Duration::from_millis(5)), None).1)).unwrap();
        assert_eq!((wait(&one), wait(&two)), (Ok(()), Ok(())));
        assert!(wait(&nowhere).is_err());
        assert!(there(&one).is_none());
        let file = std::fs::read(&one).unwrap();
        assert_eq!(file, std::fs::read(&two).unwrap());
        // Its parts, each with its sum; the rows are what was given.
        let word = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap());
        let (mut at, mut parts) = (8, Vec::new());
        while at < file.len() {
            let len = word(at) as usize;
            assert_eq!(word(at + 8 + len), crc32(0, &file[at + 4..at + 8 + len]));
            parts.push((String::from_utf8_lossy(&file[at + 4..at + 8]).into_owned(), at + 8, len));
            at += 12 + len;
        }
        assert_eq!(parts.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["IHDR", "IDAT", "IEND"]);
        assert_eq!((word(parts[0].1), word(parts[0].1 + 4)), (5, 4));
        let mut rows = vec![0; 1000];
        let (rows, _) = zlib_rs::decompress_slice(&mut rows, &file[parts[1].1..][..parts[1].2], zlib_rs::InflateConfig::default());
        let want: Vec<u8> = texels.chunks(15).flat_map(|row| [&[0], row].concat()).collect();
        assert_eq!(rows, want);
        // A frame there is no picture of.
        let from = want_again(&one);
        give(from, Err("no such format".into()));
        assert_eq!(wait(&one), Err("no such format".into()));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    fn want_again(path: &Path) -> u64 {
        want(path);
        want(path)
    }
}
