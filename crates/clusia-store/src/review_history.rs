//! `review_history.json`: the user's reviews on GitHub, cached between syncs for the heatmap.

use std::fs;
use std::io;

use clusia_core::{Paths, ReviewHistory};

use crate::atomic::{quarantine, write_atomic};
use crate::now_unix;

/// The cached history, or none when there is no file. An unreadable file is moved aside.
pub fn load_review_history(paths: &Paths) -> io::Result<Option<ReviewHistory>> {
    let path = paths.review_history_file();
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice(&bytes) {
        Ok(history) => Ok(Some(history)),
        Err(e) => {
            let moved = quarantine(&path, now_unix())?;
            tracing::warn!(error = %e, file = %moved.display(), "the review history was unreadable and was quarantined");
            Ok(None)
        }
    }
}

pub fn save_review_history(paths: &Paths, history: &ReviewHistory) -> io::Result<()> {
    let json = serde_json::to_vec(history).map_err(io::Error::other)?;
    write_atomic(&paths.review_history_file(), &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clusia_core::SubmittedReview;

    #[test]
    fn the_history_round_trips_and_a_bad_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        assert_eq!(load_review_history(&paths).unwrap(), None);
        let history = ReviewHistory {
            host: "github.com".into(),
            fetched_unix: 100,
            from_unix: 10,
            reviews: vec![SubmittedReview {
                id: "PRR_1".into(),
                url: "https://github.com/acme/widgets/pull/7#pullrequestreview-1".into(),
                pr: "acme/widgets#7".parse().unwrap(),
                state: "APPROVED".into(),
                submitted_unix: 50,
            }],
        };
        save_review_history(&paths, &history).unwrap();
        assert_eq!(load_review_history(&paths).unwrap(), Some(history));
        fs::write(paths.review_history_file(), b"{not json").unwrap();
        assert_eq!(load_review_history(&paths).unwrap(), None);
        assert!(!paths.review_history_file().exists(), "moved aside");
    }
}
