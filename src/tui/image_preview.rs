use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use image::{ImageReader, Limits};
use ratatui::{
    buffer::Buffer,
    layout::{Rect, Size},
    widgets::Widget,
};
use ratatui_image::{
    Resize,
    picker::{Picker, ProtocolType},
    sliced::{SignedPosition, SlicedImage, SlicedProtocol},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    fs::{File, OpenOptions},
    io::{BufReader, Cursor, Read},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};

pub(crate) const RESERVED_ROWS: usize = 10;
pub(crate) const MAX_CACHE_ENTRIES: usize = 16;
const QUEUE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ImageDigest(pub(crate) [u8; 32]);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SourceIdentity {
    request_path: PathBuf,
    opened_path: PathBuf,
    bytes: u64,
    digest: ImageDigest,
}

impl SourceIdentity {
    pub(crate) fn matches(&self, path: &std::path::Path, bytes: u64, digest: ImageDigest) -> bool {
        self.request_path == path
            && self.opened_path.is_absolute()
            && self.bytes == bytes
            && self.digest == digest
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreviewRequest {
    pub(crate) activity_id: crate::output::ActivityId,
    pub(crate) generation: u64,
    pub(crate) path: PathBuf,
    pub(crate) expected_bytes: u64,
    pub(crate) expected_digest: ImageDigest,
    pub(crate) width: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreviewError;

#[derive(Debug, Clone)]
pub(crate) struct PreparedPreview {
    pub(crate) activity_id: crate::output::ActivityId,
    pub(crate) generation: u64,
    pub(crate) path: PathBuf,
    pub(crate) expected_bytes: u64,
    pub(crate) source_identity: Option<SourceIdentity>,
    pub(crate) width: u16,
    pub(crate) result: Result<Arc<DebugProtocol>, PreviewError>,
}

#[derive(Debug, Clone)]
pub(crate) enum PreviewState {
    Pending,
    Ready(Arc<DebugProtocol>),
    Error,
}

#[derive(Debug, Clone)]
pub(crate) struct PreviewCacheEntry {
    pub(crate) generation: u64,
    pub(crate) path: PathBuf,
    pub(crate) expected_bytes: u64,
    pub(crate) expected_digest: ImageDigest,
    pub(crate) width: u16,
    pub(crate) state: PreviewState,
    pub(crate) last_used: u64,
}

pub(crate) struct DebugProtocol(pub(crate) SlicedProtocol);

impl fmt::Debug for DebugProtocol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DebugProtocol(..)")
    }
}

pub(crate) fn render(protocol: &DebugProtocol, area: Rect, row_offset: i16, buffer: &mut Buffer) {
    SlicedImage::new(&protocol.0, SignedPosition::from((0, row_offset))).render(area, buffer);
}

pub(crate) fn picker_for_terminal() -> Picker {
    // Avoid stdio capability probes: their detached reader can consume user input after timeout.
    let protocol = protocol_for_environment(
        std::env::var("TERM_PROGRAM").ok().as_deref(),
        std::env::var("TERM").ok().as_deref(),
        std::env::var("LC_TERMINAL").ok().as_deref(),
        std::env::var_os("KITTY_WINDOW_ID").is_some(),
        std::env::var_os("TMUX").is_some(),
        std::env::var_os("KONSOLE_VERSION").is_some(),
    );
    let mut picker = picker_with_terminal_cell_size();
    picker.set_protocol_type(protocol.unwrap_or(ProtocolType::Halfblocks));
    picker
}

#[allow(deprecated)]
fn picker_with_terminal_cell_size() -> Picker {
    if let Ok(size) = crossterm::terminal::window_size()
        && let (Some(width), Some(height)) = (
            size.width.checked_div(size.columns),
            size.height.checked_div(size.rows),
        )
        && width > 0
        && height > 0
    {
        return Picker::from_fontsize(ratatui_image::FontSize::new(width, height));
    }
    Picker::halfblocks()
}

fn protocol_for_environment(
    term_program: Option<&str>,
    term: Option<&str>,
    lc_terminal: Option<&str>,
    kitty_window: bool,
    tmux: bool,
    konsole: bool,
) -> Option<ProtocolType> {
    if tmux || konsole {
        return None;
    }
    let term_program = term_program.unwrap_or_default().to_ascii_lowercase();
    if ["infinitty", "ghostty", "kitty"]
        .iter()
        .any(|name| term_program.contains(name))
    {
        return Some(ProtocolType::Kitty);
    }
    if [
        "wezterm", "iterm", "vscode", "tabby", "hyper", "mintty", "rio", "bobcat", "warp",
    ]
    .iter()
    .any(|name| term_program.contains(name))
        || lc_terminal.is_some_and(|value| value.to_ascii_lowercase().contains("iterm"))
    {
        return Some(ProtocolType::Iterm2);
    }
    let term = term.unwrap_or_default().to_ascii_lowercase();
    if kitty_window || term.contains("kitty") {
        return Some(ProtocolType::Kitty);
    }
    if term.contains("sixel") || term.contains("foot") {
        return Some(ProtocolType::Sixel);
    }
    None
}

pub(crate) struct PreviewWorker {
    requests: Sender<PreviewRequest>,
    results: Receiver<PreparedPreview>,
    latest: Arc<Mutex<HashMap<crate::output::ActivityId, u64>>>,
}

impl PreviewWorker {
    pub(crate) fn start(picker: Picker) -> Self {
        let (requests, rx) = bounded::<PreviewRequest>(QUEUE);
        let (tx, results) = bounded::<PreparedPreview>(QUEUE);
        let latest = Arc::new(Mutex::new(HashMap::new()));
        let worker_latest = Arc::clone(&latest);
        let _ = thread::Builder::new()
            .name("tui-image-preview".into())
            .spawn(move || {
                while let Ok(request) = rx.recv() {
                    if !request_is_current(&worker_latest, &request) {
                        if tx.send(stale_result(request)).is_err() {
                            break;
                        }
                        continue;
                    }
                    let prepared = prepare(&picker, &request);
                    let (source_identity, result) = match prepared {
                        Ok((identity, protocol)) => (Some(identity), Ok(protocol)),
                        Err(error) => (None, Err(error)),
                    };
                    let result = PreparedPreview {
                        activity_id: request.activity_id.clone(),
                        generation: request.generation,
                        path: request.path.clone(),
                        expected_bytes: request.expected_bytes,
                        source_identity,
                        width: request.width,
                        result,
                    };
                    if tx.send(result).is_err() {
                        break;
                    }
                }
            });
        Self {
            requests,
            results,
            latest,
        }
    }

    pub(crate) fn request(&self, request: PreviewRequest) -> bool {
        if let Ok(mut latest) = self.latest.lock() {
            latest.insert(request.activity_id.clone(), request.generation);
        } else {
            return false;
        }
        match self.requests.try_send(request.clone()) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                if let Ok(mut latest) = self.latest.lock()
                    && latest.get(&request.activity_id) == Some(&request.generation)
                {
                    latest.remove(&request.activity_id);
                }
                false
            }
        }
    }

    pub(crate) fn retain_requests(&self, desired: &HashSet<crate::output::ActivityId>) {
        if let Ok(mut latest) = self.latest.lock() {
            latest.retain(|activity_id, _| desired.contains(activity_id));
        }
    }

    pub(crate) fn try_result(&self) -> Option<PreparedPreview> {
        self.results.try_recv().ok()
    }

    pub(crate) fn result_receiver(&self) -> Receiver<PreparedPreview> {
        self.results.clone()
    }
}

fn request_is_current(
    latest: &Mutex<HashMap<crate::output::ActivityId, u64>>,
    request: &PreviewRequest,
) -> bool {
    latest.lock().ok().and_then(|latest| {
        latest
            .get(&request.activity_id)
            .copied()
            .map(|generation| generation == request.generation)
    }) == Some(true)
}

fn stale_result(request: PreviewRequest) -> PreparedPreview {
    PreparedPreview {
        activity_id: request.activity_id,
        generation: request.generation,
        path: request.path,
        expected_bytes: request.expected_bytes,
        source_identity: None,
        width: request.width,
        result: Err(PreviewError),
    }
}

fn prepare(
    picker: &Picker,
    request: &PreviewRequest,
) -> Result<(SourceIdentity, Arc<DebugProtocol>), PreviewError> {
    if request.width == 0 || !request.path.is_absolute() {
        return Err(PreviewError);
    }
    crate::config::validate_view_image_max_image_bytes(request.expected_bytes)
        .map_err(|_| PreviewError)?;
    let (file, mut source_identity) = open_validated_source(request)?;
    let mut bytes = Vec::new();
    file.take(request.expected_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| PreviewError)?;
    if u64::try_from(bytes.len()).ok() != Some(request.expected_bytes)
        || Sha256::digest(&bytes).as_slice() != request.expected_digest.0
    {
        return Err(PreviewError);
    }
    source_identity.digest = request.expected_digest;
    let mut limits = Limits::default();
    limits.max_alloc = Some(64 * 1024 * 1024);
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    let mut reader = ImageReader::new(BufReader::new(Cursor::new(bytes)))
        .with_guessed_format()
        .map_err(|_| PreviewError)?;
    reader.limits(limits);
    let image = reader.decode().map_err(|_| PreviewError)?;
    let size = Size::new(request.width, RESERVED_ROWS as u16);
    let protocol = if picker.protocol_type() == ProtocolType::Halfblocks {
        SlicedProtocol::new_with_resize(picker, image, size, Resize::Fit(None))
    } else {
        SlicedProtocol::new_with_resize(picker, image.clone(), size, Resize::Fit(None)).or_else(
            |_| {
                SlicedProtocol::new_with_resize(
                    &Picker::halfblocks(),
                    image,
                    size,
                    Resize::Fit(None),
                )
            },
        )
    }
    .map_err(|_| PreviewError)?;
    Ok((source_identity, Arc::new(DebugProtocol(protocol))))
}

fn open_validated_source(request: &PreviewRequest) -> Result<(File, SourceIdentity), PreviewError> {
    let metadata = std::fs::symlink_metadata(&request.path).map_err(|_| PreviewError)?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() != request.expected_bytes
    {
        return Err(PreviewError);
    }
    let canonical = request.path.canonicalize().map_err(|_| PreviewError)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(&request.path).map_err(|_| PreviewError)?;
    let metadata = file.metadata().map_err(|_| PreviewError)?;
    if !metadata.is_file() || metadata.len() != request.expected_bytes {
        return Err(PreviewError);
    }
    Ok((
        file,
        SourceIdentity {
            request_path: request.path.clone(),
            opened_path: canonical,
            bytes: metadata.len(),
            digest: request.expected_digest,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(path: PathBuf, width: u16) -> PreviewRequest {
        let bytes = std::fs::read(&path).unwrap_or_default();
        let expected_bytes = bytes.len() as u64;
        PreviewRequest {
            activity_id: crate::output::ActivityId::new("preview-test"),
            generation: 1,
            path,
            expected_bytes,
            expected_digest: ImageDigest(Sha256::digest(&bytes).into()),
            width,
        }
    }

    #[test]
    fn fixed_footprint_and_cache_are_bounded() {
        assert_eq!(RESERVED_ROWS, 10);
        assert_eq!(MAX_CACHE_ENTRIES, 16);
    }

    #[test]
    fn halfblock_protocol_prepares_and_renders_clipped_rows() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("preview.png");
        let pixels = image::ImageBuffer::from_pixel(400, 400, image::Rgba([0, 255, 0, 255]));
        image::DynamicImage::ImageRgba8(pixels).save(&path).unwrap();
        let (_, protocol) = prepare(&Picker::halfblocks(), &request(path, 12)).unwrap();
        let area = Rect::new(0, 0, 12, 4);
        let mut buffer = Buffer::empty(area);

        render(&protocol, area, -2, &mut buffer);

        assert!(
            buffer.content.iter().any(|cell| {
                cell.symbol() != " "
                    || cell.bg != ratatui::style::Color::Reset
                    || cell.fg != ratatui::style::Color::Reset
            }),
            "halfblock fallback should write visible cells"
        );
    }

    #[test]
    fn source_validation_rejects_size_changes_and_non_regular_files() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("preview.png");
        std::fs::write(&path, b"not-an-image").unwrap();
        let mut changed = request(path, 12);
        changed.expected_bytes += 1;
        assert!(open_validated_source(&changed).is_err());

        let directory = request(temp.path().to_path_buf(), 12);
        assert!(open_validated_source(&directory).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn source_validation_rejects_symlinks_and_fifos() {
        use std::os::unix::{fs::symlink, net::UnixListener};
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("source.png");
        std::fs::write(&file, b"image").unwrap();
        let link = temp.path().join("link.png");
        symlink(&file, &link).unwrap();
        assert!(open_validated_source(&request(link, 12)).is_err());

        let socket = temp.path().join("socket.png");
        let _listener = UnixListener::bind(&socket).unwrap();
        assert!(open_validated_source(&request(socket, 12)).is_err());
    }

    #[test]
    fn source_identity_keeps_request_path_when_canonical_path_differs() {
        let temp = tempfile::tempdir().unwrap();
        let directory = temp.path().join("nested");
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("..").join("preview.png");
        std::fs::write(temp.path().join("preview.png"), b"image").unwrap();
        let request = request(path.clone(), 12);

        let (_, identity) = open_validated_source(&request).unwrap();

        assert_ne!(identity.opened_path, path);
        assert!(identity.matches(&path, request.expected_bytes, request.expected_digest));
    }

    #[test]
    fn preparation_rejects_same_size_image_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("preview.png");
        image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(
            8,
            8,
            image::Rgba([0, 255, 0, 255]),
        ))
        .save(&path)
        .unwrap();
        let request = request(path.clone(), 12);
        image::DynamicImage::ImageRgba8(image::ImageBuffer::from_pixel(
            8,
            8,
            image::Rgba([255, 0, 0, 255]),
        ))
        .save(&path)
        .unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().len(),
            request.expected_bytes
        );

        assert!(prepare(&Picker::halfblocks(), &request).is_err());
    }
    #[test]
    fn cache_coalesces_requests_rejects_stale_results_and_stays_bounded() {
        let state = crate::tui::state::MissionControlState::default();
        let id = crate::output::ActivityId::new("preview-cache");
        let path = PathBuf::from("/tmp/preview-cache.png");
        let first = state
            .prepare_preview_request(id.clone(), path.clone(), 10, 20)
            .unwrap();
        assert!(
            state
                .prepare_preview_request(id.clone(), path.clone(), 10, 20)
                .is_none()
        );
        let second = state
            .prepare_preview_request(id.clone(), path, 10, 21)
            .unwrap();
        assert_ne!(first.generation, second.generation);
        assert!(!state.store_preview_result(PreparedPreview {
            activity_id: id.clone(),
            generation: first.generation,
            path: first.path,
            expected_bytes: first.expected_bytes,
            source_identity: None,
            width: first.width,
            result: Err(PreviewError),
        }));
        assert!(state.store_preview_result(PreparedPreview {
            activity_id: id.clone(),
            generation: second.generation,
            path: second.path,
            expected_bytes: second.expected_bytes,
            source_identity: None,
            width: second.width,
            result: Err(PreviewError),
        }));

        for index in 0..MAX_CACHE_ENTRIES + 4 {
            let id = crate::output::ActivityId::new(format!("bounded-{index}"));
            let request = state
                .prepare_preview_request(
                    id.clone(),
                    PathBuf::from(format!("/tmp/bounded-{index}.png")),
                    10,
                    20,
                )
                .unwrap();
            let _ = state.store_preview_result(PreparedPreview {
                activity_id: id,
                generation: request.generation,
                path: request.path,
                expected_bytes: request.expected_bytes,
                source_identity: None,
                width: request.width,
                result: Err(PreviewError),
            });
        }
        assert_eq!(state.preview_cache.borrow().len(), MAX_CACHE_ENTRIES);
        assert!(state.preview_cache_entry(&id).is_none());
    }

    #[test]
    fn stale_request_tracking_skips_work_before_source_access() {
        let latest = Mutex::new(HashMap::new());
        let request = PreviewRequest {
            activity_id: crate::output::ActivityId::new("stale-before-decode"),
            generation: 7,
            path: PathBuf::from("/does/not/need/to/exist.png"),
            expected_bytes: 10,
            expected_digest: ImageDigest([0; 32]),
            width: 20,
        };
        assert!(!request_is_current(&latest, &request));
        latest
            .lock()
            .unwrap()
            .insert(request.activity_id.clone(), request.generation);
        assert!(request_is_current(&latest, &request));
    }

    #[test]
    fn terminal_protocol_detection_is_environment_only_and_conservative() {
        assert_eq!(
            protocol_for_environment(
                Some("infinitty"),
                Some("xterm-256color"),
                None,
                false,
                false,
                false
            ),
            Some(ProtocolType::Kitty)
        );
        assert_eq!(
            protocol_for_environment(
                Some("iTerm.app"),
                Some("xterm-256color"),
                None,
                false,
                false,
                false
            ),
            Some(ProtocolType::Iterm2)
        );
        assert_eq!(
            protocol_for_environment(None, Some("foot"), None, false, false, false),
            Some(ProtocolType::Sixel)
        );
        assert_eq!(
            protocol_for_environment(None, Some("xterm-256color"), None, true, true, false),
            None
        );
        assert_eq!(
            protocol_for_environment(
                Some("infinitty"),
                Some("tmux-256color"),
                None,
                false,
                true,
                false
            ),
            None
        );
        assert_eq!(
            protocol_for_environment(
                Some("iTerm.app"),
                Some("tmux-256color"),
                None,
                false,
                true,
                false
            ),
            None
        );
        assert_eq!(
            protocol_for_environment(None, Some("foot"), None, false, true, false),
            None
        );
        assert_eq!(
            protocol_for_environment(
                Some("Konsole"),
                Some("xterm-256color"),
                None,
                false,
                false,
                true
            ),
            None
        );
    }

    #[test]
    fn active_login_suppresses_transcript_media() {
        let mut state = crate::tui::state::MissionControlState::default();
        state.start_active_login("openai-codex".to_string());
        assert!(state.transcript_media_overlays_suppressed());
    }
}
