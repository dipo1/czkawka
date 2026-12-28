use std::ffi::OsStr;

use indexmap::IndexSet;

use crate::{
    common::{
        consts::{AUDIO_FILES_TAGS_EXTENSIONS, TEXT_FILES_EXTENSIONS, VIDEO_FILES_EXTENSIONS},
        image_extensions::IMAGE_EXTENSIONS,
    },
    flc,
    helpers::messages::Messages,
};

/// Which files outside of the allowed list are still collected, because the tool recognizes them by their content
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
enum UnlistedFiles {
    #[default]
    Skip,
    OnlyWithoutExtension,
    All,
}

#[derive(Debug, Clone, Default)]
pub struct Extensions {
    allowed_extensions_hashset: IndexSet<String>,
    excluded_extensions_hashset: IndexSet<String>,
    allowed_extensions_all_invalid: bool,
    custom_extensions_accepted: bool,
    content_recognized: bool,
    unlisted_files: UnlistedFiles,
}

impl Extensions {
    pub fn new() -> Self {
        Default::default()
    }

    pub(crate) fn filter_extensions(file_extensions: Vec<String>) -> (IndexSet<String>, Messages) {
        let mut messages = Messages::new();

        let extensions_hashset: IndexSet<String> = file_extensions
            .into_iter()
            .flat_map(|e| match e.trim().trim_start_matches('.').to_lowercase().as_str() {
                "image" => IMAGE_EXTENSIONS.iter().map(std::string::ToString::to_string).collect(),
                "video" => VIDEO_FILES_EXTENSIONS
                    .iter()
                    .map(std::string::ToString::to_string)
                    .collect(),
                "music" => AUDIO_FILES_TAGS_EXTENSIONS
                    .iter()
                    .map(std::string::ToString::to_string)
                    .collect(),
                "text" => TEXT_FILES_EXTENSIONS
                    .iter()
                    .map(std::string::ToString::to_string)
                    .collect(),
                _ => vec![e],
            })
            .filter_map(|extension| {
                let e = extension.trim().trim_start_matches('.').to_lowercase();
                if e.is_empty() {
                    return None;
                }

                if e.contains(' ') {
                    messages
                        .warnings
                        .push(flc!("core_invalid_extension_contains_space", extension = extension));
                    return None;
                }
                if e.contains('.') {
                    messages
                        .warnings
                        .push(flc!("core_invalid_extension_contains_dot", extension = extension));
                    return None;
                }
                Some(e)
            })
            .collect();

        (extensions_hashset, messages)
    }

    pub(crate) fn set_allowed_extensions(&mut self, allowed_extensions: Vec<String>) -> Messages {
        let any_input = allowed_extensions.iter().any(|e| !e.trim().is_empty());
        let (extensions, messages) = Self::filter_extensions(allowed_extensions);

        // Otherwise a list with only invalid tokens is indistinguishable from an empty list, which allows every file
        self.allowed_extensions_all_invalid = any_input && extensions.is_empty();
        self.allowed_extensions_hashset = extensions;
        messages
    }

    pub(crate) fn set_excluded_extensions(&mut self, excluded_extensions: Vec<String>) -> Messages {
        let (extensions, messages) = Self::filter_extensions(excluded_extensions);

        self.excluded_extensions_hashset = extensions;
        messages
    }

    /// Lets the user add extensions unknown to the tool, e.g. "dat" in similar videos
    pub(crate) fn accept_custom_extensions(&mut self) {
        self.custom_extensions_accepted = true;
    }

    /// Collects also files outside of the allowed list, the tool must check their content (see `is_listed`)
    pub(crate) fn accept_files_recognized_by_content(&mut self) {
        self.content_recognized = true;
    }

    fn contains_extension(extensions: &IndexSet<String>, extension: &str) -> bool {
        if extension.chars().all(|c| c.is_ascii_lowercase()) {
            extensions.contains(extension)
        } else {
            extensions.contains(&extension.to_lowercase())
        }
    }

    /// False means that the file was collected only to have its content checked
    pub(crate) fn is_listed(&self, file_name: &OsStr) -> bool {
        file_name
            .to_str()
            .and_then(|name| name.rsplit_once('.'))
            .is_some_and(|(_, extension)| Self::contains_extension(&self.allowed_extensions_hashset, extension))
    }

    #[expect(clippy::string_slice)] // Valid, because we address go to dot, which is known ascii character
    pub(crate) fn check_if_entry_have_valid_extension(&self, file_name: &OsStr) -> bool {
        if self.allowed_extensions_hashset.is_empty() && self.excluded_extensions_hashset.is_empty() {
            return true;
        }

        // Using entry_data.path().extension() is a lot of slower, even 5 times
        let Some(file_name_str) = file_name.to_str() else {
            return false;
        };
        let Some(extension_idx) = file_name_str.rfind('.') else {
            // A file without extension cannot match an allow list, but it is not excluded either
            return self.allowed_extensions_hashset.is_empty() || self.unlisted_files != UnlistedFiles::Skip;
        };
        let extension = &file_name_str[extension_idx + 1..];

        if !self.allowed_extensions_hashset.is_empty()
            && Self::contains_extension(&self.allowed_extensions_hashset, extension)
        {
            return true;
        }

        let unlisted_accepted = self.allowed_extensions_hashset.is_empty()
            || match self.unlisted_files {
                UnlistedFiles::Skip => false,
                UnlistedFiles::OnlyWithoutExtension => extension.is_empty(),
                UnlistedFiles::All => true,
            };
        unlisted_accepted && !Self::contains_extension(&self.excluded_extensions_hashset, extension)
    }

    // E.g. when using similar videos, user can provide extensions like "mp4,flv", but if user provide "mp4,jpg" then
    // it will be only "mp4" because "jpg" is not valid extension for videos
    // Tools that accept custom extensions also keep those that do not belong to any other known type of files
    fn intersection_allowed_extensions(&mut self, file_extensions: &[&str]) {
        let custom_extensions_accepted = self.custom_extensions_accepted;
        self.allowed_extensions_hashset.retain(|ext| {
            let ext = ext.as_str();
            file_extensions.contains(&ext) || (custom_extensions_accepted && !Self::belongs_to_known_type(ext))
        });
    }

    fn belongs_to_known_type(extension: &str) -> bool {
        [
            IMAGE_EXTENSIONS,
            VIDEO_FILES_EXTENSIONS,
            AUDIO_FILES_TAGS_EXTENSIONS,
            TEXT_FILES_EXTENSIONS,
        ]
        .iter()
        .any(|extensions| extensions.contains(&extension))
    }

    // Tool extensions may be set by the tool itself, e.g. similar images may only use image extensions
    pub(crate) fn set_and_validate_extensions(&mut self, tool_extensions: Option<&[&str]>) -> Result<(), String> {
        if self.allowed_extensions_all_invalid {
            return Err(flc!("core_allowed_extensions_all_invalid"));
        }

        let user_set_any_allowed_extensions = !self.allowed_extensions_hashset.is_empty();
        let tool_have_any_extensions = tool_extensions.is_some();

        // If user not set any extensions and tool not have any allowed extension, it is fine
        if !user_set_any_allowed_extensions && !tool_have_any_extensions {
            return Ok(());
        }

        if let Some(tool_extensions) = tool_extensions {
            // If there is no selected allowed extensions, that means that are all allowed
            // If there are some allowed extensions, we need to do intersection with tool extensions
            if user_set_any_allowed_extensions {
                self.intersection_allowed_extensions(tool_extensions);
            } else {
                self.allowed_extensions_hashset = tool_extensions
                    .iter()
                    .map(|ext| ext.trim_start_matches('.').to_string())
                    .collect();
            }
        }

        // The excluded list must stay complete, files recognized by content are still checked against it
        let excluded_extensions = &self.excluded_extensions_hashset;
        self.allowed_extensions_hashset
            .retain(|ext| !excluded_extensions.contains(ext));

        // The user list limits the scan, but it cannot name files without extension
        self.unlisted_files = match (self.content_recognized, user_set_any_allowed_extensions) {
            (false, _) => UnlistedFiles::Skip,
            (true, true) => UnlistedFiles::OnlyWithoutExtension,
            (true, false) => UnlistedFiles::All,
        };

        if self.allowed_extensions_hashset.is_empty() {
            if let Some(tool_extensions) = tool_extensions {
                Err(flc!(
                    "core_needs_allowed_extensions_limited_by_tool",
                    extensions = tool_extensions.join(", ")
                ))
            } else {
                Err(flc!("core_needs_allowed_extensions"))
            }
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn test_filter_extensions_basic_and_replacements() {
        // Empty string
        let (exts, msgs) = Extensions::filter_extensions(Vec::new());
        assert!(exts.is_empty());
        assert!(msgs.messages.is_empty() && msgs.warnings.is_empty() && msgs.errors.is_empty());

        // Basic extensions
        let (exts, msgs) = Extensions::filter_extensions(vec!["jpg".to_string(), "png".to_string(), "gif".to_string()]);
        assert_eq!(exts.len(), 3);
        assert!(exts.contains("jpg") && exts.contains("png") && exts.contains("gif"));
        assert!(msgs.warnings.is_empty());

        // With dots
        let (exts, _) = Extensions::filter_extensions(vec![".jpg".to_string(), ".png".to_string()]);
        assert_eq!(exts.len(), 2);
        assert!(exts.contains("jpg") && exts.contains("png"));

        // IMAGE replacement
        let (exts, _) = Extensions::filter_extensions(vec!["IMAGE".to_string()]);
        assert!(exts.contains("jpg") && exts.contains("png") && exts.contains("bmp"));

        // VIDEO replacement
        let (exts, _) = Extensions::filter_extensions(vec!["VIDEO".to_string()]);
        assert!(exts.contains("mp4") && exts.contains("mkv") && exts.contains("avi"));

        // Invalid extensions with dot inside
        let (exts, msgs) =
            Extensions::filter_extensions(vec!["jpg".to_string(), "test.bad".to_string(), "png".to_string()]);
        assert_eq!(exts.len(), 2);
        assert!(!exts.contains("test.bad"));
        assert!(msgs.warnings.iter().any(|w| w.contains("test.bad")));

        // Invalid extensions with space
        let (exts, msgs) =
            Extensions::filter_extensions(vec!["jpg".to_string(), "bad ext".to_string(), "png".to_string()]);
        assert!(!exts.contains("bad ext"));
        assert!(msgs.warnings.iter().any(|w| w.contains("bad ext")));
    }

    #[test]
    fn test_check_if_entry_have_valid_extension() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_jpg = temp_dir.path().join("test.jpg");
        let file_png = temp_dir.path().join("test.PNG");
        let file_gif = temp_dir.path().join("test.gif");
        let file_txt = temp_dir.path().join("test.txt");
        let file_no_ext = temp_dir.path().join("noext");

        fs::write(&file_jpg, "test").unwrap();
        fs::write(&file_png, "test").unwrap();
        fs::write(&file_gif, "test").unwrap();
        fs::write(&file_txt, "test").unwrap();
        fs::write(&file_no_ext, "test").unwrap();

        // No extensions set - all should pass
        let ext = Extensions::new();
        assert!(
            ext.check_if_entry_have_valid_extension(
                &fs::read_dir(&temp_dir)
                    .unwrap()
                    .find(|e| e.as_ref().unwrap().file_name() == "test.jpg")
                    .unwrap()
                    .unwrap()
                    .file_name()
            )
        );

        // Allowed extensions
        let mut ext = Extensions::new();
        ext.set_allowed_extensions(vec!["jpg".to_string(), "png".to_string()]);
        let entries: Vec<_> = fs::read_dir(&temp_dir).unwrap().map(|e| e.unwrap()).collect();
        assert!(
            ext.check_if_entry_have_valid_extension(
                &entries
                    .iter()
                    .find(|e| e.file_name() == "test.jpg")
                    .unwrap()
                    .file_name()
            )
        );
        assert!(
            ext.check_if_entry_have_valid_extension(
                &entries
                    .iter()
                    .find(|e| e.file_name() == "test.PNG")
                    .unwrap()
                    .file_name()
            )
        ); // case insensitive
        assert!(
            !ext.check_if_entry_have_valid_extension(
                &entries
                    .iter()
                    .find(|e| e.file_name() == "test.gif")
                    .unwrap()
                    .file_name()
            )
        );
        assert!(!ext.check_if_entry_have_valid_extension(
            &entries.iter().find(|e| e.file_name() == "noext").unwrap().file_name()
        ));

        // Excluded extensions
        let mut ext = Extensions::new();
        ext.set_excluded_extensions(vec!["txt".to_string()]);
        assert!(
            ext.check_if_entry_have_valid_extension(
                &entries
                    .iter()
                    .find(|e| e.file_name() == "test.jpg")
                    .unwrap()
                    .file_name()
            )
        );
        assert!(
            !ext.check_if_entry_have_valid_extension(
                &entries
                    .iter()
                    .find(|e| e.file_name() == "test.txt")
                    .unwrap()
                    .file_name()
            )
        );
    }

    #[test]
    fn test_extensionless_file_passes_exclude_only_filter() {
        let mut ext = Extensions::new();
        ext.set_excluded_extensions(vec!["tmp".to_string()]);
        assert!(ext.check_if_entry_have_valid_extension(OsStr::new("README")));
        assert!(!ext.check_if_entry_have_valid_extension(OsStr::new("a.tmp")));

        let mut ext = Extensions::new();
        ext.set_allowed_extensions(vec!["txt".to_string()]);
        assert!(!ext.check_if_entry_have_valid_extension(OsStr::new("README")));
    }

    fn video_extensions(allowed: &[&str], excluded: &[&str], content_recognized: bool) -> Extensions {
        let mut ext = Extensions::new();
        ext.set_allowed_extensions(allowed.iter().map(ToString::to_string).collect());
        ext.set_excluded_extensions(excluded.iter().map(ToString::to_string).collect());
        ext.accept_custom_extensions();
        if content_recognized {
            ext.accept_files_recognized_by_content();
        }
        ext
    }

    fn accepts(ext: &Extensions, file_name: &str) -> bool {
        ext.check_if_entry_have_valid_extension(OsStr::new(file_name))
    }

    #[test]
    fn test_custom_extensions_replace_or_extend_tool_extensions() {
        let mut ext = video_extensions(&["dat"], &[], false);
        ext.set_and_validate_extensions(Some(VIDEO_FILES_EXTENSIONS)).unwrap();
        assert!(accepts(&ext, "a.dat") && accepts(&ext, "a.DAT"));
        assert!(!accepts(&ext, "a.mp4") && !accepts(&ext, "a.bin") && !accepts(&ext, "a"));

        let mut ext = video_extensions(&["VIDEO", "dat"], &[], false);
        ext.set_and_validate_extensions(Some(VIDEO_FILES_EXTENSIONS)).unwrap();
        assert!(accepts(&ext, "a.dat") && accepts(&ext, "a.mp4"));
    }

    #[test]
    fn test_custom_extensions_skip_other_known_types() {
        let mut ext = video_extensions(&["mp4", "jpg", "mp3", "txt"], &[], false);
        ext.set_and_validate_extensions(Some(VIDEO_FILES_EXTENSIONS)).unwrap();
        assert!(accepts(&ext, "a.mp4"));
        assert!(!accepts(&ext, "a.jpg") && !accepts(&ext, "a.mp3") && !accepts(&ext, "a.txt"));

        let mut ext = video_extensions(&["jpg"], &[], false);
        ext.set_and_validate_extensions(Some(VIDEO_FILES_EXTENSIONS))
            .unwrap_err();
    }

    #[test]
    fn test_custom_extensions_are_rejected_by_other_tools() {
        let mut ext = Extensions::new();
        ext.set_allowed_extensions(vec!["jpg".to_string(), "dat".to_string()]);
        ext.set_and_validate_extensions(Some(IMAGE_EXTENSIONS)).unwrap();
        assert!(accepts(&ext, "a.jpg"));
        assert!(!accepts(&ext, "a.dat"));
    }

    #[test]
    fn test_files_recognized_by_content() {
        let mut ext = video_extensions(&[], &["mkv", "iso"], true);
        ext.set_and_validate_extensions(Some(VIDEO_FILES_EXTENSIONS)).unwrap();
        for name in ["a", "a.", "a.bin", "a.mp4"] {
            assert!(accepts(&ext, name), "{name}");
        }
        assert!(!accepts(&ext, "a.mkv") && !accepts(&ext, "a.ISO"));
        assert!(ext.is_listed(OsStr::new("a.MP4")));
        assert!(!ext.is_listed(OsStr::new("a.bin")) && !ext.is_listed(OsStr::new("a")));

        // A list given by the user still limits files that have an extension
        let mut ext = video_extensions(&["mp4"], &[], true);
        ext.set_and_validate_extensions(Some(VIDEO_FILES_EXTENSIONS)).unwrap();
        assert!(accepts(&ext, "a") && accepts(&ext, "a.") && accepts(&ext, "a.mp4"));
        assert!(!accepts(&ext, "a.bin") && !accepts(&ext, "a.mkv"));
    }

    #[test]
    fn test_only_invalid_allowed_extensions_are_rejected() {
        let mut ext = Extensions::new();
        ext.set_allowed_extensions(vec!["*.txt".to_string()]);
        assert!(ext.set_and_validate_extensions(None).is_err());

        let mut ext = Extensions::new();
        ext.set_allowed_extensions(vec!["*.txt".to_string(), "md".to_string()]);
        ext.set_and_validate_extensions(None).unwrap();

        let mut ext = Extensions::new();
        ext.set_allowed_extensions(vec![" ".to_string()]);
        ext.set_and_validate_extensions(None).unwrap();
    }
}
