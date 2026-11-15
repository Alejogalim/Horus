//! What a paired app may read.
//!
//! A scope is a plain string such as `life:read`. On top of its scopes an app
//! carries resource filters: the tags and page subtrees it may read. Everything
//! here is stored as one JSON object on the app's row and checked in Rust for
//! every request.
//!
//! Later parts add their own scope string (a `collections:read` tool only needs
//! [`COLLECTIONS_READ`] to exist and the tool to name it); this module does not
//! need a new field for that.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::error::DoorError;
use crate::{Error, Result};

/// Read Life pages, their text, links and tags.
pub const LIFE_READ: &str = "life:read";
/// Write notes into the Inbox and propose edits the owner reviews.
pub const LIFE_INBOX: &str = "life:inbox";
/// Read collections and their entries. Arrives with the collections part.
pub const COLLECTIONS_READ: &str = "collections:read";
/// Search by meaning. Arrives with the semantic search part.
pub const SEMANTIC_READ: &str = "semantic:read";
/// Read projects, their graph, notes, tags, links and tours — even while the
/// vault is locked.
pub const PROJECTS_READ: &str = "projects:read";
/// Write notes, tags, links, tour steps and draft tours into a project.
pub const PROJECTS_WRITE: &str = "projects:write";
/// Read a document's name and extracted text. Never its original bytes.
pub const DOCUMENTS_READ: &str = "documents:read";
/// Read calendar events from the sources the owner has not hidden. Never a
/// link or the connector's own ids.
pub const CALENDAR_READ: &str = "calendar:read";
/// Read connector mail from the sources the owner has not hidden. Never
/// attachments or links.
pub const MAIL_READ: &str = "mail:read";

/// Every scope the door knows, for validating a pairing.
pub const KNOWN_SCOPES: &[&str] = &[
    LIFE_READ,
    LIFE_INBOX,
    COLLECTIONS_READ,
    SEMANTIC_READ,
    PROJECTS_READ,
    PROJECTS_WRITE,
    DOCUMENTS_READ,
    CALENDAR_READ,
    MAIL_READ,
];

pub const MAX_TAG_CHARS: usize = 40;
const MAX_SCOPES: usize = 64;
const MAX_SUBTREES: usize = 256;
const MAX_COLLECTION_FILTERS: usize = 256;
const MAX_COLLECTION_FILTER_CHARS: usize = 200;

fn default_sections() -> BTreeSet<String> {
    BTreeSet::from([LIFE_READ.to_owned()])
}

/// An app's scopes and resource filters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppScopes {
    /// Scope strings the app holds, e.g. `["life:read"]`.
    #[serde(default = "default_sections")]
    pub sections: BTreeSet<String>,
    /// Tags that open pages to this app. Empty means no tag restriction.
    #[serde(default)]
    pub tags: BTreeSet<String>,
    /// Page ids whose subtrees this app may read. Empty means the whole tree.
    #[serde(default)]
    pub subtrees: BTreeSet<Uuid>,
    /// Collection ids or names whose entries this app may read. Empty (the
    /// default) means every collection its scopes open, minus Private ones.
    /// An id matches one collection; a name matches every collection with that
    /// name, so an id is the precise choice.
    #[serde(default)]
    pub collections: BTreeSet<String>,
    /// Folder ids or names whose documents this app may read, subfolders
    /// included. Empty (the default) means every document its scope opens,
    /// minus Private ones. A document at the top level is not opened by a
    /// non-empty allow-list: the list means "only these folders".
    #[serde(default)]
    pub document_folders: BTreeSet<String>,
}

impl Default for AppScopes {
    fn default() -> Self {
        Self {
            sections: default_sections(),
            tags: BTreeSet::new(),
            subtrees: BTreeSet::new(),
            collections: BTreeSet::new(),
            document_folders: BTreeSet::new(),
        }
    }
}

impl AppScopes {
    /// Read Life, with no tag or subtree restriction.
    pub fn life_read() -> Self {
        Self::default()
    }

    pub fn allows(&self, scope: &str) -> bool {
        self.sections.contains(scope)
    }

    pub fn allows_life(&self) -> bool {
        self.allows(LIFE_READ)
    }

    /// Whether tags restrict what this app may read.
    pub fn tag_restricted(&self) -> bool {
        !self.tags.is_empty()
    }

    /// Whether subtrees restrict what this app may read.
    pub fn subtree_restricted(&self) -> bool {
        !self.subtrees.is_empty()
    }

    /// Whether a collection allow-list restricts this app.
    pub fn collection_restricted(&self) -> bool {
        !self.collections.is_empty()
    }

    /// Whether a document-folder allow-list restricts this app.
    pub fn document_restricted(&self) -> bool {
        !self.document_folders.is_empty()
    }

    /// Check the shape, so a pairing cannot store nonsense. Whether the
    /// subtrees exist is checked against the vault by [`super::apps::create`].
    pub fn validate(&self) -> Result<()> {
        if self.sections.len() > MAX_SCOPES {
            return Err(Error::InvalidInput("too many scopes".into()));
        }
        for scope in &self.sections {
            if !KNOWN_SCOPES.contains(&scope.as_str()) {
                return Err(Error::InvalidInput(format!("unknown scope: {scope}")));
            }
        }
        if self.tags.len() > MAX_SCOPES {
            return Err(Error::InvalidInput("too many tag filters".into()));
        }
        for tag in &self.tags {
            if tag.is_empty()
                || tag.chars().count() > MAX_TAG_CHARS
                || tag.chars().any(char::is_control)
            {
                return Err(Error::InvalidInput(format!("invalid tag filter: {tag}")));
            }
        }
        if self.subtrees.len() > MAX_SUBTREES {
            return Err(Error::InvalidInput("too many subtree filters".into()));
        }
        if self.collections.len() > MAX_COLLECTION_FILTERS {
            return Err(Error::InvalidInput("too many collection filters".into()));
        }
        for filter in &self.collections {
            if filter.is_empty()
                || filter.chars().count() > MAX_COLLECTION_FILTER_CHARS
                || filter.chars().any(char::is_control)
            {
                return Err(Error::InvalidInput(format!(
                    "invalid collection filter: {filter}"
                )));
            }
        }
        if self.document_folders.len() > MAX_COLLECTION_FILTERS {
            return Err(Error::InvalidInput("too many folder filters".into()));
        }
        for filter in &self.document_folders {
            if filter.is_empty()
                || filter.chars().count() > MAX_COLLECTION_FILTER_CHARS
                || filter.chars().any(char::is_control)
            {
                return Err(Error::InvalidInput(format!(
                    "invalid folder filter: {filter}"
                )));
            }
        }
        Ok(())
    }

    /// Lower-case tags the way the page index stores them.
    pub fn normalised(mut self) -> Self {
        self.tags = self
            .tags
            .into_iter()
            .map(|tag| tag.trim().trim_start_matches('#').to_lowercase())
            .filter(|tag| !tag.is_empty())
            .collect();
        // A collection allow-list may name an id or a name; both are compared
        // without case, and ids are already lower-case.
        self.collections = self
            .collections
            .into_iter()
            .map(|value| value.trim().to_lowercase())
            .filter(|value| !value.is_empty())
            .collect();
        self.document_folders = self
            .document_folders
            .into_iter()
            .map(|value| value.trim().to_lowercase())
            .filter(|value| !value.is_empty())
            .collect();
        self
    }

    /// Parse the JSON stored on the app row.
    pub fn from_json(text: &str) -> Result<Self> {
        let scopes: AppScopes = serde_json::from_str(text)
            .map_err(|_| Error::InvalidInput("the app's scopes are not valid JSON".into()))?;
        Ok(scopes.normalised())
    }

    /// The JSON stored on the app row.
    pub fn to_json(&self) -> String {
        // Serialising plain strings and UUIDs cannot fail.
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_owned())
    }
}

/// A scope check made into a door error.
pub fn require(scopes: &AppScopes, scope: &str) -> std::result::Result<(), DoorError> {
    if scopes.allows(scope) {
        Ok(())
    } else {
        Err(DoorError::forbidden(format!(
            "this app does not have the {scope} scope"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_scopes_read_life_only() {
        let scopes = AppScopes::default();
        assert!(scopes.allows_life());
        assert!(!scopes.allows(LIFE_INBOX));
        assert!(!scopes.allows(DOCUMENTS_READ));
        assert!(!scopes.allows(SEMANTIC_READ));
        assert!(!scopes.tag_restricted());
        assert!(!scopes.subtree_restricted());
        assert!(scopes.validate().is_ok());
    }

    #[test]
    fn unknown_scopes_are_rejected() {
        let scopes = AppScopes {
            sections: BTreeSet::from(["keys:read".to_owned()]),
            ..Default::default()
        };
        assert!(matches!(scopes.validate(), Err(Error::InvalidInput(_))));
    }

    #[test]
    fn tags_are_lower_cased_and_hash_stripped() {
        let scopes = AppScopes {
            tags: BTreeSet::from(["#Chemistry".to_owned(), " IB ".to_owned()]),
            ..Default::default()
        };
        let normalised = scopes.normalised();
        assert_eq!(
            normalised.tags,
            BTreeSet::from(["chemistry".to_owned(), "ib".to_owned()])
        );
        assert!(normalised.validate().is_ok());
    }

    #[test]
    fn scopes_round_trip_through_the_stored_json() {
        let scopes = AppScopes {
            sections: BTreeSet::from([LIFE_READ.to_owned(), LIFE_INBOX.to_owned()]),
            tags: BTreeSet::from(["chem".to_owned()]),
            subtrees: BTreeSet::from([Uuid::now_v7()]),
            collections: BTreeSet::from(["books".to_owned()]),
            document_folders: BTreeSet::from(["school".to_owned()]),
        };
        let parsed = AppScopes::from_json(&scopes.to_json()).unwrap();
        assert_eq!(parsed, scopes);
    }

    #[test]
    fn a_missing_scope_is_forbidden() {
        let error = require(&AppScopes::default(), LIFE_INBOX).unwrap_err();
        assert_eq!(error.code, super::super::DoorErrorCode::Forbidden);
    }
}
