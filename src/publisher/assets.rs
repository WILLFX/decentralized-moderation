//! Local draft hints. Never use a filename or a restored reference as inspection evidence.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assets {
    pub file_reference: String,
    pub file_name: String,
    pub pending: Option<LocalFile>,
    pub link: String,
    pub collection: bool,
    pub editing_link: bool,
    // File picker state is never restored as evidence from a draft.
    #[serde(skip)]
    pub recovery: LocalRecovery,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LocalFile {
    pub name: String,
    pub reference: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum LocalRecovery {
    #[default]
    None,
    Check,
    Retry,
}

#[derive(PartialEq, Debug)]
pub(super) enum Selection {
    Current,
    Resume,
    Different,
    New,
}

impl Assets {
    pub fn choose(&mut self, file: LocalFile, current: &str, collection: bool) -> Selection {
        self.recovery = if (!collection && file.reference == current)
            || file.reference == self.file_reference
        {
            LocalRecovery::Check
        } else {
            LocalRecovery::None
        };
        if !collection && !current.is_empty() && file.reference == current {
            self.pending = None;
            self.editing_link = false;
            self.file_reference = file.reference;
            self.file_name = file.name;
            return Selection::Current;
        }
        let choice = match &self.pending {
            Some(old) if old.reference == file.reference => Selection::Resume,
            Some(_) => Selection::Different,
            None if self.file_name == file.name && self.file_reference != file.reference => {
                Selection::Different
            }
            None => Selection::New,
        };
        self.pending = Some(file);
        choice
    }

    pub fn replacing(&self) -> bool {
        self.pending.is_some() || self.editing_link
    }

    pub fn accepts_upload(&self, reference: &str) -> bool {
        match self.recovery {
            LocalRecovery::Check => false,
            LocalRecovery::Retry => self.recovery_reference() == reference,
            LocalRecovery::None => self
                .pending
                .as_ref()
                .is_some_and(|f| f.reference == reference),
        }
    }

    pub fn recovery_reference(&self) -> &str {
        if self.recovery != LocalRecovery::None {
            if let Some(file) = &self.pending {
                return &file.reference;
            }
        }
        &self.file_reference
    }

    pub fn accept_file(&mut self, reference: &str) -> bool {
        if !self.accepts_upload(reference) {
            return false;
        }
        self.recovery = LocalRecovery::None;
        let Some(file) = self.pending.take() else {
            return true;
        };
        self.file_reference = file.reference;
        self.file_name = file.name;
        self.editing_link = false;
        true
    }

    pub fn active_label(&self, reference: &str, collection: bool) -> String {
        if reference.is_empty() {
            return "No active content".into();
        }
        let source = if collection {
            "Collection".to_owned()
        } else if self.file_reference == reference && !self.file_name.is_empty() {
            format!("File · {}", self.file_name)
        } else {
            "Swarm reference".into()
        };
        let short = if reference.len() == 66 && reference.is_ascii() {
            format!("{}…{}", &reference[..10], &reference[58..])
        } else {
            reference.to_owned()
        };
        format!("{source} · {short}")
    }
}
