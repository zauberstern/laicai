//! A file the server reads again whenever it has changed.
//!
//! Looking costs one `stat`, so it is done before every request, and what
//! an operator or a script writes counts from the next one on. A file that
//! is gone or cannot be read has no old meaning to fall back on: whoever
//! changed it meant something, and the server that carried on as before
//! would be the only one not to know.

use std::fs::{File, Metadata};
use std::io::Read;
use std::time::{Duration, SystemTime};

/// A file changed less than this long before it was read may change again
/// without its time stamp showing it.
const UNSETTLED: Duration = Duration::from_secs(2);

type Reader<T> = Box<dyn Fn(&str) -> Result<T, String> + Send>;

pub(crate) struct Watched<T> {
    path: String,
    read: Reader<T>,
    /// What the file looked like when read, if it had settled.
    seen: Option<(SystemTime, u64)>,
    said: Option<T>,
    /// What is withheld while the file cannot be read, for the operator.
    without: &'static str,
}

impl<T> Watched<T> {
    /// Reads the file at `path`, which has to exist and make sense.
    pub(crate) fn open(
        path: &str,
        without: &'static str,
        read: impl Fn(&str) -> Result<T, String> + Send + 'static,
    ) -> Result<Watched<T>, String> {
        let mut watched = Watched {
            path: path.to_owned(),
            read: Box::new(read),
            seen: None,
            said: None,
            without,
        };
        watched.refresh().map_err(|e| format!("{path}: {e}"))?;
        Ok(watched)
    }

    /// What the file says now; `None` while it cannot be read.
    pub(crate) fn now(&mut self) -> Option<&T> {
        let could = self.said.is_some();
        match self.refresh() {
            Err(e) => {
                self.said = None;
                self.seen = None;
                if could {
                    eprintln!("laicai: {}: {e}; {}", self.path, self.without);
                }
            }
            Ok(()) if !could => eprintln!("laicai: {}: readable again", self.path),
            Ok(()) => {}
        }
        self.said.as_ref()
    }

    fn refresh(&mut self) -> Result<(), String> {
        let looks = |found: Metadata| {
            let changed = found.modified().map_err(|e| e.to_string())?;
            Ok::<_, String>((changed, found.len()))
        };
        let now = looks(std::fs::metadata(&self.path).map_err(|e| e.to_string())?)?;
        if self.seen == Some(now) {
            return Ok(());
        }
        let mut file = File::open(&self.path).map_err(|e| e.to_string())?;
        let opened = looks(file.metadata().map_err(|e| e.to_string())?)?;
        let mut text = String::new();
        file.read_to_string(&mut text).map_err(|e| e.to_string())?;
        self.said = Some((self.read)(&text)?);
        let settled = SystemTime::now()
            .duration_since(opened.0)
            .is_ok_and(|age| age > UNSETTLED);
        self.seen = settled.then_some(opened);
        Ok(())
    }
}
