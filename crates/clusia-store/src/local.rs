//! `local-reviews.json`: which repository and branch each local review stands for.

use std::fs;
use std::io;

use clusia_core::{LocalReviews, Paths};

use crate::atomic::{quarantine, write_atomic};
use crate::now_unix;

/// The local reviews, or none when there is no file. An unreadable file is moved aside.
pub fn load_local_reviews(paths: &Paths) -> io::Result<LocalReviews> {
    let path = paths.local_reviews_file();
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(LocalReviews::default()),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice(&bytes) {
        Ok(list) => Ok(list),
        Err(e) => {
            let moved = quarantine(&path, now_unix())?;
            tracing::warn!(error = %e, file = %moved.display(), "the local reviews were unreadable and were quarantined");
            Ok(LocalReviews::default())
        }
    }
}

pub fn save_local_reviews(paths: &Paths, list: &LocalReviews) -> io::Result<()> {
    let json = serde_json::to_vec_pretty(list).map_err(io::Error::other)?;
    write_atomic(&paths.local_reviews_file(), &json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_round_trips_and_a_missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        assert_eq!(load_local_reviews(&paths).unwrap(), LocalReviews::default());
        let mut list = LocalReviews::default();
        list.add("/Users/octo/widgets", "widgets", "fix", "main");
        save_local_reviews(&paths, &list).unwrap();
        assert_eq!(load_local_reviews(&paths).unwrap(), list);
    }

    #[test]
    fn an_unreadable_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::new(dir.path());
        fs::write(paths.local_reviews_file(), b"not json").unwrap();
        assert_eq!(load_local_reviews(&paths).unwrap(), LocalReviews::default());
        assert!(!paths.local_reviews_file().exists());
    }
}
