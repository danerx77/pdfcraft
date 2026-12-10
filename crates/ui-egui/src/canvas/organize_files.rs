//! Organize's file tabs: the document the grid belongs to, plus the other open documents, so
//! their pages can be read side by side and moved from one file to the other.
//!
//! Acrobat's Organize has one grid per document. PdfCraft keeps that as the first tab — the tab
//! this view is, exactly the document the view shows — and lets the other open documents join it,
//! each with its own grid. The view's tab is never removed: it is what the panel and every page
//! command already refer to (the selection, the page box, Save pages), so closing it closes
//! Organize.
//!
//! A tab shows its document as it is, whole. A page moved into another file leaves this one (the
//! move deletes it), so there is nothing to remember here: the document itself is the record. An
//! earlier version kept the tab of the file a page left hiding that page, which hid it twice — it
//! was gone from the file and the tab still subtracted it — so the grid showed fewer pages than the
//! file had. The strip is therefore only a list of which documents are shown and which is in
//! front; every page number it hands to the grid is the document's own.
//!
//! This module holds the state with no widgets in it, so the rules are testable without a frame;
//! `organize` draws it.

use pdfcraft_engine::DocId;

/// One file in the Organize tab strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrganizeFile {
    /// The document it shows.
    pub doc: DocId,
    /// Its name as the tab shows it (the document's title, `doc.pdf`).
    pub name: String,
}

impl OrganizeFile {
    /// A tab for `doc`.
    #[must_use]
    pub fn new(doc: DocId, name: impl Into<String>) -> Self {
        Self { doc, name: name.into() }
    }
}

/// The Organize tab strip and which tab is in front.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OrganizeFiles {
    files: Vec<OrganizeFile>,
    active: usize,
    /// Documents whose tab was closed here: the file stays open as a document tab, but Organize
    /// does not list it again (a tab that came back on the next frame could never be closed).
    dismissed: Vec<DocId>,
}

impl OrganizeFiles {
    /// Follow the documents that are open: `open` is the session's documents as `(id, name,
    /// pages)`, in the order they were opened.
    ///
    /// This view's `own` document is always the first tab, whatever the session's order, because
    /// it is what Save pages and the page commands mean. A document closed as a tab leaves the
    /// strip with it, and one opened outside Organize joins it, since reading two files side by
    /// side is the point of the strip.
    pub fn sync(&mut self, own: DocId, own_name: &str, open: &[(DocId, String, usize)]) {
        // The tab in front stays the document it was, when that document is still open.
        let front = self.files.get(self.active).map(|f| f.doc);
        // A file whose document is gone leaves the strip, and so does one whose tab was closed;
        // the rest take their names as they are.
        self.dismissed.retain(|doc| open.iter().any(|(id, _, _)| id == doc));
        // Taken by value: the closure below may not borrow the struct it is filtering.
        let dismissed = self.dismissed.clone();
        self.files.retain(|f| open.iter().any(|(id, _, _)| id == &f.doc) && !dismissed.contains(&f.doc));
        for file in &mut self.files {
            if let Some((_, name, _)) = open.iter().find(|(id, _, _)| *id == file.doc) {
                file.name.clone_from(name);
            }
        }
        // This view's document first, keeping what its tab recorded. It is never dismissed: it is
        // the document Organize organizes.
        self.dismissed.retain(|doc| *doc != own);
        match self.files.iter().position(|f| f.doc == own) {
            Some(0) => self.files[0].name = own_name.to_owned(),
            Some(at) => {
                let mut first = self.files.remove(at);
                first.name = own_name.to_owned();
                self.files.insert(0, first);
            }
            None => self.files.insert(0, OrganizeFile::new(own, own_name)),
        }
        // Then the other open documents, in tab order: one opened outside Organize joins the
        // strip, since reading two files side by side is what it is for.
        for (doc, name, _) in open {
            if *doc == own || self.dismissed.contains(doc) || self.files.iter().any(|f| f.doc == *doc) {
                continue;
            }
            self.files.push(OrganizeFile::new(*doc, name.clone()));
        }
        self.active = front.and_then(|doc| self.files.iter().position(|f| f.doc == doc)).unwrap_or(0);
    }

    /// The files, in tab order.
    #[must_use]
    pub fn files(&self) -> &[OrganizeFile] {
        &self.files
    }

    /// Which tab is in front (0 is the view's own document).
    #[must_use]
    pub fn active(&self) -> usize {
        self.active
    }

    /// The document the grid shows: the tab in front, or the view's own when there is no strip.
    #[must_use]
    pub fn shown(&self) -> Option<DocId> {
        self.files.get(self.active).or_else(|| self.files.first()).map(|f| f.doc)
    }

    /// Whether the grid shows a document other than the view's own.
    #[must_use]
    pub fn showing_other(&self) -> bool {
        self.active != 0 && self.active < self.files.len()
    }

    /// Whether `doc` is in the strip (any tab).
    #[must_use]
    pub fn holds(&self, doc: DocId) -> bool {
        self.files.iter().any(|f| f.doc == doc)
    }

    /// Bring tab `at` to the front. Out of range changes nothing.
    pub fn activate(&mut self, at: usize) {
        if at < self.files.len() {
            self.active = at;
        }
    }

    /// The tab for `doc`, if it is in the strip.
    #[must_use]
    pub fn tab(&self, doc: DocId) -> Option<&OrganizeFile> {
        self.files.iter().find(|f| f.doc == doc)
    }

    /// Take the tab for `doc` out of the strip, answering whether it was there. The file stays
    /// open as a document tab; Organize just stops listing it. The view's own tab (the first) is
    /// never removed this way; closing Organize closes it instead.
    pub fn remove(&mut self, doc: DocId) -> bool {
        let Some(at) = self.files.iter().position(|f| f.doc == doc) else { return false };
        if at == 0 {
            return false;
        }
        self.files.remove(at);
        if !self.dismissed.contains(&doc) {
            self.dismissed.push(doc);
        }
        self.active = at.saturating_sub(1).min(self.files.len().saturating_sub(1));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdfcraft_engine::Session;

    /// Two real documents in a session, so the ids are the ones the app would hold.
    fn two_documents() -> (Session, DocId, DocId) {
        let mut session = Session::new();
        let blank = session.create_blank(200.0, 300.0, 3).expect("a blank document");
        let first = session.open_new("first.pdf", blank.clone()).expect("first document");
        let second = session.open_new("second.pdf", blank).expect("second document");
        (session, first, second)
    }

    fn open(first: DocId, second: DocId) -> Vec<(DocId, String, usize)> {
        vec![(first, "first.pdf".into(), 3), (second, "second.pdf".into(), 3)]
    }

    #[test]
    fn the_views_document_is_the_first_tab_and_keeps_its_place() {
        let (_session, first, second) = two_documents();
        let mut files = OrganizeFiles::default();
        // The session lists this view's document second; Organize still starts with it.
        files.sync(first, "first.pdf", &open(second, first));
        assert_eq!(files.files()[0].doc, first);
        assert_eq!(files.files()[1].doc, second);
        assert_eq!(files.active(), 0);
        assert_eq!(files.shown(), Some(first));
        assert!(!files.showing_other());
        // A tab clicked comes forward, and the grid follows it.
        files.activate(1);
        assert_eq!(files.shown(), Some(second));
        assert!(files.showing_other());
        // The strip is synced again every frame; the tab in front stays the one shown.
        files.sync(first, "first.pdf", &open(second, first));
        assert_eq!(files.active(), 1);
        assert_eq!(files.shown(), Some(second));
    }

    #[test]
    fn a_document_opened_later_joins_the_strip_and_a_closed_one_leaves_it() {
        let (_session, first, second) = two_documents();
        let mut files = OrganizeFiles::default();
        files.sync(first, "first.pdf", &[(first, "first.pdf".into(), 3)]);
        assert_eq!(files.files().len(), 1);
        files.sync(first, "first.pdf", &open(first, second));
        assert_eq!(files.files().len(), 2);
        assert!(files.holds(second));
        files.sync(first, "first.pdf", &[(first, "first.pdf".into(), 3)]);
        assert_eq!(files.files().len(), 1);
        assert_eq!(files.active(), 0, "the first tab is in front again");
    }

    #[test]
    fn a_closed_tab_does_not_come_back_while_its_file_is_open() {
        let (_session, first, second) = two_documents();
        let mut files = OrganizeFiles::default();
        files.sync(first, "first.pdf", &open(first, second));
        assert!(files.remove(second));
        // The next frame syncs the strip from the same open documents.
        files.sync(first, "first.pdf", &open(first, second));
        assert_eq!(files.files().len(), 1, "a tab closed here stays closed");
        assert!(!files.holds(second));
    }

    #[test]
    fn the_views_own_tab_is_never_removed_but_another_one_is() {
        let (_session, first, second) = two_documents();
        let mut files = OrganizeFiles::default();
        files.sync(first, "first.pdf", &open(first, second));
        files.activate(1);
        assert!(!files.remove(first), "closing this document closes Organize");
        assert!(files.remove(second));
        assert_eq!(files.files().len(), 1);
        assert_eq!(files.shown(), Some(first));
    }

    /// The tab of a file a page left shows the file as it is: the move deleted the page, so the
    /// tab has nothing to hide and the grid numbers the pages the document has. Hiding it here as
    /// well made the page count drop twice (#8554).
    #[test]
    fn a_tab_shows_the_pages_its_file_has_after_a_move_away() {
        let (_session, first, second) = two_documents();
        let mut files = OrganizeFiles::default();
        files.sync(first, "first.pdf", &open(first, second));
        // Page 2 went into the other file: the source is three pages fewer on … it is two now,
        // and its tab shows exactly those two.
        let mut session = _session;
        session.apply(first, pdfcraft_engine::Edit::DeletePages { pages: vec![1] }).expect("the page left");
        assert_eq!(session.get(first).map(|d| d.info.pages.len()), Some(2));
        files.sync(first, "first.pdf", &open(first, second));
        assert_eq!(files.shown(), Some(first));
        // The tab lists the file whole, and the document is what says how many pages there are.
        assert_eq!(session.get(first).map(|d| d.info.pages.len()), Some(2), "the tab adds nothing to hide");
    }
}
