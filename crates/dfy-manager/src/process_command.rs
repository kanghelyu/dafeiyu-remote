use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// A typed executable plus its arguments. Keeping this separate from
/// `std::process::Command` lets Windows use STARTUPINFOEX without serializing
/// credentials or arguments through a shell.
#[derive(Debug, Clone)]
pub(crate) struct DfyCommand {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<OsString>,
}

impl DfyCommand {
    pub(crate) fn new(program: &Path) -> Self {
        Self {
            program: program.to_path_buf(),
            args: Vec::new(),
        }
    }

    pub(crate) fn arg(&mut self, value: impl AsRef<OsStr>) -> &mut Self {
        self.args.push(value.as_ref().to_os_string());
        self
    }

    #[allow(dead_code)]
    pub(crate) fn args<I, S>(&mut self, values: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args.extend(
            values
                .into_iter()
                .map(|value| value.as_ref().to_os_string()),
        );
        self
    }

    #[cfg(test)]
    #[allow(dead_code)]
    pub(crate) fn get_args(&self) -> impl Iterator<Item = &OsStr> {
        self.args.iter().map(OsString::as_os_str)
    }
}
