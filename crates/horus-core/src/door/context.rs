//! The authenticated context one door request runs in.
//!
//! A handler never touches the token, the app registry or the vault lock: it
//! receives a context that already proved the app, already loaded what the app
//! may see ([`Visibility`]), and lends the unlocked [`Workspace`]. Handlers use
//! [`DoorContext::can_read_page`] and [`DoorContext::filter_pages`] so the
//! Private and scope rules apply to their results automatically.

use std::cell::{RefCell, RefMut};

use uuid::Uuid;

use super::apps::App;
use super::error::DoorError;
use super::scopes::AppScopes;
use super::visibility::Visibility;
use crate::domain::Workspace;

/// What a handler gets. Lives for one call.
pub struct DoorContext<'a> {
    app: &'a App,
    workspace: RefCell<&'a mut Workspace>,
    visibility: Visibility,
}

impl<'a> DoorContext<'a> {
    pub fn new(app: &'a App, workspace: &'a mut Workspace, visibility: Visibility) -> Self {
        Self {
            app,
            workspace: RefCell::new(workspace),
            visibility,
        }
    }

    pub fn app_id(&self) -> Uuid {
        self.app.id
    }

    pub fn app_name(&self) -> &str {
        &self.app.name
    }

    pub fn scopes(&self) -> &AppScopes {
        &self.app.scopes
    }

    /// Whether the owner let this app send what it reads to the cloud.
    pub fn cloud_allowed(&self) -> bool {
        self.app.cloud_allowed
    }

    /// The unlocked vault. Borrow it briefly; a second borrow in the same call
    /// panics, which is a bug in that handler rather than a client error.
    pub fn workspace(&self) -> RefMut<'_, &'a mut Workspace> {
        self.workspace.borrow_mut()
    }

    /// Whether the app may read this page, Private and scopes included.
    pub fn can_read_page(&self, page_id: Uuid) -> bool {
        self.visibility.can_read(page_id)
    }

    /// Refuse a page the app may not see. `not_found` rather than `forbidden`
    /// is deliberate: an app cannot learn that a private page exists.
    ///
    /// A page must also be **live**: a trashed page, a purged one or an id that
    /// never existed all answer `not_found`, so a tool can never return the
    /// content of a page the owner threw away.
    pub fn require_page(&self, page_id: Uuid) -> Result<(), DoorError> {
        if self.can_read_page(page_id) {
            Ok(())
        } else {
            Err(DoorError::not_found("that page does not exist"))
        }
    }

    /// Keep only what the app may see, in order.
    pub fn filter_pages<T>(
        &self,
        items: impl IntoIterator<Item = T>,
        page_of: impl Fn(&T) -> Uuid,
    ) -> Vec<T> {
        self.visibility.filter_pages(items, page_of)
    }

    /// The tags on a page, as the index stores them.
    pub fn tags_of(&self, page_id: Uuid) -> &[String] {
        self.visibility.tags_of(page_id)
    }

    /// Whether the app may read a document's name and extracted text.
    pub fn can_read_document(&self, document_id: Uuid) -> bool {
        self.visibility.can_read_document(document_id)
    }

    /// Refuse a document the app may not see, with `not_found` for the same
    /// reason a page is refused that way.
    pub fn require_document(&self, document_id: Uuid) -> Result<(), DoorError> {
        if self.can_read_document(document_id) {
            Ok(())
        } else {
            Err(DoorError::not_found("that document does not exist"))
        }
    }

    /// Whether the app may read a collection. Private collections and ones
    /// outside the app's allow-list are refused.
    pub fn can_read_collection(&self, collection_id: Uuid) -> bool {
        self.visibility.can_read_collection(collection_id)
    }

    /// The collection that governs a page, if the page is an entry or inside
    /// one. Used so a relation value cannot name an entry of a hidden list.
    pub fn collection_of_page(&self, page_id: Uuid) -> Option<Uuid> {
        self.visibility.collection_of_page(page_id)
    }

    /// The visibility rule itself, for tools that walk the tree.
    pub fn visibility(&self) -> &Visibility {
        &self.visibility
    }
}
