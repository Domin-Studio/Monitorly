//! A log file with bounded size, for systems without a service journal.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

const MAX_SIZE: u64 = 5 * 1024 * 1024;

/// Appends to a file and starts over at the size limit, keeping one older file as `<name>.1`.
pub struct LogFile {
    path: PathBuf,
    file: File,
    size: u64,
    max: u64,
}

impl LogFile {
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::with_limit(path, MAX_SIZE)
    }

    fn with_limit(path: &Path, max: u64) -> io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self { size: file.metadata()?.len(), path: path.to_owned(), file, max })
    }

    fn rotate(&mut self) -> io::Result<()> {
        let mut old = self.path.clone().into_os_string();
        old.push(".1");
        fs::rename(&self.path, old)?;
        self.file = OpenOptions::new().create(true).append(true).open(&self.path)?;
        self.size = 0;
        Ok(())
    }
}

impl Write for LogFile {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.size > 0 && self.size + buf.len() as u64 > self.max && self.rotate().is_err() {
            // Someone may have the old file open. Losing old lines is better than filling the disk.
            self.file.set_len(0)?;
            self.size = 0;
        }
        let n = self.file.write(buf)?;
        self.size += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_within_its_limit() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("agent.log");
        let mut l = LogFile::with_limit(&p, 10).unwrap();
        for line in ["aaaa\n", "bbbb\n", "cccc\n"] {
            l.write_all(line.as_bytes()).unwrap();
        }
        assert_eq!(fs::read_to_string(&p).unwrap(), "cccc\n");
        assert_eq!(fs::read_to_string(dir.path().join("agent.log.1")).unwrap(), "aaaa\nbbbb\n");
        drop(l);
        let mut l = LogFile::with_limit(&p, 10).unwrap();
        l.write_all(b"d\n").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "cccc\nd\n");
    }
}
