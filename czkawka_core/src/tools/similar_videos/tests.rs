use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, Once, atomic::AtomicBool},
};

use tempfile::TempDir;

use crate::{
    common::{
        config_cache_path::set_config_cache_path_test, ffmpeg_utils::check_if_ffprobe_ffmpeg_exists,
        tool_data::CommonData, traits::Search,
    },
    tools::similar_videos::{
        DEFAULT_AUDIO_LENGTH_RATIO, DEFAULT_AUDIO_MAXIMUM_DIFFERENCE, DEFAULT_AUDIO_MIN_DURATION_SECONDS,
        DEFAULT_AUDIO_SIMILARITY_PERCENT, DEFAULT_CROP_DETECT, DEFAULT_DURATION_TOLERANCE_PCT,
        DEFAULT_MIN_MATCHING_WINDOWS, DEFAULT_SUBCLIP_MIN_MATCH, DEFAULT_WINDOW_COUNT, SimilarVideos,
        SimilarVideosParameters,
    },
};

static INIT: Once = Once::new();

fn setup_cache_path() {
    INIT.call_once(|| {
        let temp_cache = TempDir::new().expect("Failed to create temp cache dir");
        let temp_config = TempDir::new().expect("Failed to create temp config dir");
        let cache_path = temp_cache.path().to_path_buf();
        let config_path = temp_config.path().to_path_buf();
        set_config_cache_path_test(cache_path, config_path);
        std::mem::forget(temp_cache);
        std::mem::forget(temp_config);
    });
}

fn make_params_visual() -> SimilarVideosParameters {
    SimilarVideosParameters::new(
        10,
        false,
        false,
        15,
        10,
        DEFAULT_CROP_DETECT,
        DEFAULT_WINDOW_COUNT,
        DEFAULT_DURATION_TOLERANCE_PCT,
        DEFAULT_MIN_MATCHING_WINDOWS,
        DEFAULT_SUBCLIP_MIN_MATCH,
        false,
        0,
        false,
        2,
        false,
        DEFAULT_AUDIO_SIMILARITY_PERCENT,
        DEFAULT_AUDIO_MAXIMUM_DIFFERENCE,
        DEFAULT_AUDIO_LENGTH_RATIO,
        DEFAULT_AUDIO_MIN_DURATION_SECONDS,
        false,
    )
}

fn make_params_audio() -> SimilarVideosParameters {
    SimilarVideosParameters::new(
        10,
        false,
        false,
        15,
        10,
        DEFAULT_CROP_DETECT,
        DEFAULT_WINDOW_COUNT,
        DEFAULT_DURATION_TOLERANCE_PCT,
        DEFAULT_MIN_MATCHING_WINDOWS,
        DEFAULT_SUBCLIP_MIN_MATCH,
        false,
        0,
        false,
        2,
        true,
        DEFAULT_AUDIO_SIMILARITY_PERCENT,
        DEFAULT_AUDIO_MAXIMUM_DIFFERENCE,
        DEFAULT_AUDIO_LENGTH_RATIO,
        DEFAULT_AUDIO_MIN_DURATION_SECONDS,
        false,
    )
}

fn get_audio_resources_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("test_resources")
        .join("audio")
}

fn copy_video(name: &str, target: &Path) {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("test_resources")
        .join("videos")
        .join(name);
    std::fs::copy(source, target).unwrap();
}

/// Two real videos without a video extension, one with it and files that are not videos
fn create_unusual_names_dir() -> TempDir {
    let temp_dir = TempDir::new().unwrap();
    let path = temp_dir.path();
    copy_video("clip.mp4", &path.join("extensionless"));
    copy_video("clip.mkv", &path.join("custom.dat"));
    copy_video("clip.mp4", &path.join("usual.mp4"));
    std::fs::write(path.join("text"), "not a video").unwrap();
    std::fs::write(path.join("text.dat2"), "not a video").unwrap();
    std::fs::write(path.join("empty"), "").unwrap();
    std::fs::copy(get_audio_resources_path().join("base.mp3"), path.join("music")).unwrap();
    temp_dir
}

fn make_finder(mut params: SimilarVideosParameters, path: &Path, check_video_headers: bool) -> SimilarVideos {
    params.check_video_headers = check_video_headers;
    let mut finder = SimilarVideos::new(params);
    finder.set_included_paths(vec![path.to_path_buf()]);
    finder.set_recursive_search(true);
    finder.set_use_cache(false);
    finder
}

fn collect_names(mut finder: SimilarVideos) -> BTreeSet<String> {
    finder.prepare_video_items().unwrap();
    finder.check_for_similar_videos(&Arc::new(AtomicBool::new(false)), None);
    finder
        .videos_to_check
        .values()
        .map(|entry| entry.path.file_name().unwrap().to_string_lossy().to_string())
        .collect()
}

fn names(expected: &[&str]) -> BTreeSet<String> {
    expected.iter().map(ToString::to_string).collect()
}

// Tests are quite limited here, due to the needing of external ffmpeg libraries and video files.
// Just tested is that searching in an empty directory works as expected - no found similar videos

#[test]
fn test_similar_videos_empty_directory() {
    let temp_dir = TempDir::new().unwrap();
    let path = temp_dir.path();

    let mut finder = SimilarVideos::new(make_params_visual());
    finder.set_included_paths(vec![path.to_path_buf()]);
    finder.set_recursive_search(true);
    finder.set_use_cache(false);

    let stop_flag = Arc::new(AtomicBool::new(false));
    finder.search(&stop_flag, None);

    let info = finder.get_information();
    assert_eq!(
        info.number_of_duplicates, 0,
        "Should find no duplicates in empty directory"
    );
    assert_eq!(info.number_of_groups, 0, "Should find no groups in empty directory");
}

#[test]
fn test_similar_videos_audio_mode_empty_directory() {
    setup_cache_path();

    let temp_dir = TempDir::new().unwrap();
    let path = temp_dir.path();

    let mut finder = SimilarVideos::new(make_params_audio());
    finder.set_included_paths(vec![path.to_path_buf()]);
    finder.set_recursive_search(true);
    finder.set_use_cache(false);

    let stop_flag = Arc::new(AtomicBool::new(false));
    finder.search(&stop_flag, None);

    let info = finder.get_information();
    assert_eq!(
        info.number_of_duplicates, 0,
        "Should find no duplicates in empty directory (audio mode)"
    );
    assert_eq!(
        info.number_of_groups, 0,
        "Should find no groups in empty directory (audio mode)"
    );
}

// Audio mode only processes VIDEO_FILES_EXTENSIONS, so MP3 audio test resources are invisible to it.
// This test verifies that scanning a directory containing only audio files (MP3) yields no results.
#[test]
fn test_similar_videos_audio_mode_ignores_non_video_files() {
    setup_cache_path();

    let test_path = get_audio_resources_path();
    assert!(
        test_path.exists(),
        "Test resources not found at \"{}\"",
        test_path.to_string_lossy()
    );

    let mut finder = SimilarVideos::new(make_params_audio());
    finder.set_included_paths(vec![test_path]);
    finder.set_recursive_search(true);
    finder.set_use_cache(false);

    let stop_flag = Arc::new(AtomicBool::new(false));
    finder.search(&stop_flag, None);

    let info = finder.get_information();
    assert_eq!(
        info.number_of_duplicates, 0,
        "Should find no video duplicates when only audio (MP3) files are present"
    );
    assert_eq!(
        info.number_of_groups, 0,
        "Should find no groups when only audio (MP3) files are present"
    );
}

#[test]
fn test_similar_videos_audio_mode_warns_about_undecodable_file() {
    setup_cache_path();

    let temp_dir = TempDir::new().unwrap();
    std::fs::write(temp_dir.path().join("undecodable.mp4"), b"invalid media").unwrap();

    // Audio mode filters by video extension, but the decoder probes the file contents.
    let audio = get_audio_resources_path().join("base.mp3");
    std::fs::copy(&audio, temp_dir.path().join("first.mp4")).unwrap();
    std::fs::copy(&audio, temp_dir.path().join("second.mp4")).unwrap();

    let mut finder = SimilarVideos::new(make_params_audio());
    finder.set_included_paths(vec![temp_dir.path().to_path_buf()]);
    finder.set_use_cache(false);

    let stop_flag = Arc::new(AtomicBool::new(false));
    finder.search(&stop_flag, None);

    assert_eq!(finder.get_information().number_of_groups, 1);
    assert_eq!(finder.get_information().number_of_duplicates, 1);
    assert!(
        finder
            .get_text_messages()
            .warnings
            .iter()
            .any(|warning| warning.contains("undecodable.mp4") && warning.contains("unsupported format")),
        "Expected a warning naming the undecodable file and the reason it was skipped"
    );
}

#[cfg(target_family = "unix")]
#[test]
fn test_similar_videos_hide_hard_links() {
    use std::fs;

    use tempfile::TempDir;

    let temp_dir = TempDir::new().unwrap();
    let path = temp_dir.path();

    let vid1_path = path.join("video1.mp4");
    let vid2_path = path.join("video2.mp4");
    fs::write(&vid1_path, b"dummy content").unwrap();

    #[cfg(target_family = "unix")]
    fs::hard_link(&vid1_path, &vid2_path).unwrap();
    #[cfg(target_family = "windows")]
    {
        if fs::hard_link(&vid1_path, &vid2_path).is_err() {
            return;
        }
    }

    {
        let mut finder = SimilarVideos::new(make_params_visual());
        finder.set_hide_hard_links(true);
        finder.set_included_paths(vec![path.to_path_buf()]);
        finder.set_recursive_search(true);
        finder.set_use_cache(false);

        let stop_flag = Arc::new(AtomicBool::new(false));
        finder.check_for_similar_videos(&stop_flag, None);

        assert_eq!(finder.videos_to_check.len(), 1);
    }

    {
        let mut finder = SimilarVideos::new(make_params_visual());
        finder.set_hide_hard_links(false);
        finder.set_included_paths(vec![path.to_path_buf()]);
        finder.set_recursive_search(true);
        finder.set_use_cache(false);

        let stop_flag = Arc::new(AtomicBool::new(false));
        finder.check_for_similar_videos(&stop_flag, None);

        assert_eq!(finder.videos_to_check.len(), 2);
    }
}

#[test]
fn test_similar_videos_reference_mode_deletes_only_non_reference() {
    use std::fs;

    use crate::{
        common::{tool_data::DeleteMethod, traits::DeletingItems},
        tools::similar_videos::VideosEntry,
    };

    let temp_dir = TempDir::new().unwrap();
    let reference = temp_dir.path().join("reference.mp4");
    let duplicate = temp_dir.path().join("duplicate.mp4");
    fs::write(&reference, "ref").unwrap();
    fs::write(&duplicate, "dup").unwrap();

    let mk = |path: &Path| VideosEntry {
        path: path.to_path_buf(),
        size: 3,
        modified_date: 0,
        signature: None,
        error: String::new(),
        fps: None,
        codec: None,
        bitrate: None,
        width: None,
        height: None,
        duration: None,
        thumbnail_path: None,
    };

    let mut finder = SimilarVideos::new(make_params_visual());
    finder.set_delete_method(DeleteMethod::Delete);
    finder.set_move_to_trash(false);
    finder.set_use_reference_folders(true);
    finder.similar_referenced_vectors = vec![(mk(&reference), vec![mk(&duplicate)])];

    let stop_flag = Arc::new(AtomicBool::new(false));
    let _ = finder.delete_files(&stop_flag, None);

    assert!(reference.exists(), "Reference video must be kept");
    assert!(!duplicate.exists(), "Non-reference duplicate must be deleted (#1643)");
}

#[test]
fn test_unusual_names_are_skipped_by_default() {
    let temp_dir = create_unusual_names_dir();
    let finder = make_finder(make_params_visual(), temp_dir.path(), false);
    assert_eq!(collect_names(finder), names(&["usual.mp4"]));
}

#[test]
fn test_custom_allowed_extension_is_scanned() {
    let temp_dir = create_unusual_names_dir();

    let mut finder = make_finder(make_params_visual(), temp_dir.path(), false);
    finder.set_allowed_extensions(vec!["dat".to_string()]);
    assert_eq!(collect_names(finder), names(&["custom.dat"]));

    let mut finder = make_finder(make_params_visual(), temp_dir.path(), false);
    finder.set_allowed_extensions(vec!["VIDEO".to_string(), "dat".to_string()]);
    assert_eq!(collect_names(finder), names(&["custom.dat", "usual.mp4"]));
}

#[test]
fn test_header_check_finds_only_real_videos() {
    let temp_dir = create_unusual_names_dir();
    let finder = make_finder(make_params_visual(), temp_dir.path(), true);
    assert_eq!(
        collect_names(finder),
        names(&["custom.dat", "extensionless", "usual.mp4"])
    );
}

#[test]
fn test_header_check_respects_extension_lists() {
    let temp_dir = create_unusual_names_dir();

    let mut finder = make_finder(make_params_visual(), temp_dir.path(), true);
    finder.set_excluded_extensions(vec!["dat".to_string(), "mp4".to_string()]);
    assert_eq!(collect_names(finder), names(&["extensionless"]));

    let mut finder = make_finder(make_params_visual(), temp_dir.path(), true);
    finder.set_allowed_extensions(vec!["mp4".to_string()]);
    assert_eq!(collect_names(finder), names(&["extensionless", "usual.mp4"]));
}

#[test]
fn test_header_check_stops_when_requested() {
    let temp_dir = create_unusual_names_dir();
    let mut finder = make_finder(make_params_audio(), temp_dir.path(), true);
    finder.search(&Arc::new(AtomicBool::new(true)), None);
    assert!(finder.get_stopped_search());
    assert_eq!(finder.get_information().number_of_groups, 0);
}

fn assert_groups_unusual_names(params: SimilarVideosParameters) {
    let temp_dir = create_unusual_names_dir();
    let mut finder = make_finder(params, temp_dir.path(), true);
    finder.search(&Arc::new(AtomicBool::new(false)), None);

    assert_eq!(finder.get_text_messages().warnings, Vec::<String>::new());
    assert_eq!(finder.get_similar_videos().len(), 1);
    assert_eq!(finder.get_similar_videos()[0].len(), 3);
}

#[test]
fn test_audio_mode_groups_videos_with_unusual_names() {
    setup_cache_path();
    assert_groups_unusual_names(make_params_audio());
}

// Skipped when ffmpeg or ffprobe is not installed
#[test]
fn test_visual_mode_groups_videos_with_unusual_names() {
    if !check_if_ffprobe_ffmpeg_exists() {
        return;
    }
    setup_cache_path();
    assert_groups_unusual_names(make_params_visual());
}
