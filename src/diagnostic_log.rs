#[cfg(all(windows, not(test)))]
use crate::{desktop_runtime::Phase, Status};
#[cfg(all(windows, not(test)))]
use std::path::PathBuf;
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

const MAX_BYTES: u64 = 1_048_576;

#[cfg(all(windows, not(test)))]
pub(crate) struct DiagnosticLog {
    path: Option<PathBuf>,
    phase: Option<Phase>,
    check: Option<String>,
}

#[cfg(all(windows, not(test)))]
impl DiagnosticLog {
    pub(crate) fn new() -> Self {
        let path = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|p| p.join(crate::APP_FOLDER).join("collector.log"));
        let mut log = Self {
            path,
            phase: None,
            check: None,
        };
        log.record("started");
        log
    }

    fn record(&mut self, event: &str) {
        if let Some(path) = &self.path {
            let _ = append(path, event);
        }
    }

    pub(crate) fn phase(&mut self, phase: Phase) {
        if self.phase != Some(phase) {
            self.phase = Some(phase);
            self.record(&format!("phase={phase:?}"));
        }
    }

    pub(crate) fn observation(&mut self, status: Option<&Status>) {
        let diagnostic = match status {
            Some(Status::Unreadable(d) | Status::UnknownHero(d)) => Some(d),
            _ => None,
        };
        let check = diagnostic.map(|d| format!("{} {}", d.check, d.state));
        if check != self.check {
            self.check = check;
            match diagnostic {
                Some(d) => self.record(&format!(
                    "check={} {} {} {}",
                    d.check, d.detail, d.state, d.context
                )),
                None => self.record("check=cleared"),
            }
        }
    }
}

fn regular(path: &Path, directory: bool) -> io::Result<u64> {
    let m = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    if (directory && !m.is_dir()) || (!directory && !m.is_file()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(m.len())
}

fn append(path: &Path, event: &str) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    match fs::create_dir(parent) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e),
    }
    regular(parent, true)?;
    let line = format!(
        "{} version={} {}\n",
        httpdate::fmt_http_date(std::time::SystemTime::now()),
        env!("CARGO_PKG_VERSION"),
        event
    );
    if line.len() as u64 > MAX_BYTES {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let size = match regular(path, false) {
        Ok(n) => n,
        Err(e) if e.kind() == io::ErrorKind::NotFound => 0,
        Err(e) => return Err(e),
    };
    if size.saturating_add(line.len() as u64) > MAX_BYTES {
        let rotated = path.with_extension("log.1");
        match regular(&rotated, false) {
            Ok(_) => fs::remove_file(&rotated)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        fs::rename(path, rotated)?;
    }
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?
        .write_all(line.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotates_and_caps_log() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let path = root.join("collector.log");
        append(&path, "started").unwrap();
        fs::write(&path, vec![b'x'; MAX_BYTES as usize]).unwrap();
        append(&path, "check=clock_seconds.missing").unwrap();
        assert!(fs::metadata(&path).unwrap().len() < MAX_BYTES);
        assert_eq!(
            fs::metadata(path.with_extension("log.1")).unwrap().len(),
            MAX_BYTES
        );
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("check=clock_seconds.missing"));
        fs::remove_dir_all(root).unwrap();
    }
}
