//! `usage.jsonl`: append-only log of what each agent turn spent.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};

use clusia_core::Paths;
use clusia_core::usage::UsageRecord;

pub fn append_usage(paths: &Paths, record: &UsageRecord) -> io::Result<()> {
    let path = paths.usage_file();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut line = serde_json::to_vec(record).map_err(io::Error::other)?;
    line.push(b'\n');
    // One write per line with O_APPEND keeps concurrent appends from interleaving.
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(&line)
}

/// Every record in the order it was written, and how many lines could not be read.
pub fn read_usage(paths: &Paths) -> io::Result<(Vec<UsageRecord>, usize)> {
    let text = match fs::read(paths.usage_file()) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
        Err(e) => return Err(e),
    };
    let mut skipped = 0;
    let mut out = Vec::new();
    for line in text
        .split(|&b| b == b'\n')
        .filter(|l| !l.trim_ascii().is_empty())
    {
        match serde_json::from_slice::<UsageRecord>(line) {
            Ok(record) => out.push(record),
            Err(_) => skipped += 1,
        }
    }
    Ok((out, skipped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clusia_core::config::HarnessKind;
    use clusia_core::usage::{TokenCounts, TurnOrigin};

    fn record(at: i64, tokens: Option<TokenCounts>, cost_usd: Option<f64>) -> UsageRecord {
        UsageRecord {
            at,
            pr: "acme/widgets#7".parse().unwrap(),
            turn: 1,
            origin: TurnOrigin::Security,
            agent: HarnessKind::ClaudeCode,
            tokens,
            cost_usd,
        }
    }

    #[test]
    fn records_read_back_in_the_order_they_were_written() {
        let dir = tempfile::tempdir().unwrap();
        let p = Paths::new(dir.path());
        assert_eq!(read_usage(&p).unwrap(), (vec![], 0));
        let first = record(
            1,
            Some(TokenCounts {
                input: 10,
                output: 20,
                cache_read: 30,
                cache_write: 40,
            }),
            Some(0.25),
        );
        let second = record(2, None, None);
        append_usage(&p, &first).unwrap();
        append_usage(&p, &second).unwrap();
        assert_eq!(read_usage(&p).unwrap(), (vec![first, second], 0));
    }

    #[test]
    fn a_line_that_cannot_be_read_is_skipped_and_counted() {
        let dir = tempfile::tempdir().unwrap();
        let p = Paths::new(dir.path());
        append_usage(&p, &record(1, None, None)).unwrap();
        let mut f = OpenOptions::new()
            .append(true)
            .open(p.usage_file())
            .unwrap();
        f.write_all(b"garbage\n\n\xff\xfe\n").unwrap();
        append_usage(&p, &record(3, None, None)).unwrap();
        let (got, skipped) = read_usage(&p).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(skipped, 2);
    }
}
