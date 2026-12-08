//! Organize's file tabs: the document the grid belongs to, plus the other open documents, so
//! their pages can be read side by side and moved from one file to the other.
//!
//! Acrobat's Organize has one grid per document. PdfCraft keeps that as the first tab — the tab
//! this view is, exactly the document the view shows — and lets the other open documents join it,
//! each with its own grid. The view's tab is never removed: it is what the panel and every page
//! command already refer to (the selection, the page box, Save pages), so closing it closes
//! Organize.
//!
//! A page that goes to another file is taken out of this one, so a tab shows the document's pages
//! minus the ones another file has taken. That is what [`OrganizeFile::hidden`] records, and why
//! every edit that changes a document's order or count has to tell the strip: [`OrganizeFiles`]
//! would otherwise keep hiding the wrong pages after an ordinary drag.
//!
//! This module holds the state and the page arithmetic with no widgets in it, so the rules are
//! testable without a frame; `organize` draws it.

use pdfcraft_engine::DocId;

/// One file in the Organize tab strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrganizeFile {
    /// The document it shows.
    pub doc: DocId,
    /// Its name as the tab shows it (the document's title, `doc.pdf`).
    pub name: String,
    /// The pages another file has taken, which this tab does not show. Ascending.
    pub hidden: Vec<usize>,
}

impl OrganizeFile {
    /// A tab for `doc` showing all of it.
    #[must_use]
    pub fn new(doc: DocId, name: impl Into<String>) -> Self {
        Self { doc, name: name.into(), hidden: Vec::new() }
    }

    /// How many of the document's `pages` pages the tab shows.
    #[must_use]
    pub fn shown(&self, pages: usize) -> usize {
        pages.saturating_sub(self.hidden.len())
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

    /// The pages of `doc` its tab shows, out of the document's indices `pages` (ascending): the
    /// ones no other file has taken.
    #[must_use]
    pub fn pages_shown(&self, doc: DocId, pages: &[usize]) -> Vec<usize> {
        match self.tab(doc) {
            Some(f) if !f.hidden.is_empty() => pages.iter().copied().filter(|p| !f.hidden.contains(p)).collect(),
            _ => pages.to_vec(),
        }
    }

    /// The indices of the pages the tab of `doc` shows, for a document of `count` pages.
    #[must_use]
    pub fn shown_pages(&self, doc: DocId, count: usize) -> Vec<usize> {
        let all: Vec<usize> = (0..count).collect();
        self.pages_shown(doc, &all)
    }

    /// Note that `pages` of `from` left it, into another document: they fall out of its record,
    /// and the pages after them move down to their new indices.
    pub fn took(&mut self, from: DocId, pages: &[usize]) {
        let Some(tab) = self.files.iter_mut().find(|f| f.doc == from) else { return };
        if pages.is_empty() {
            return;
        }
        // Only pages the tab showed go away (the grid offers no others), so no hidden index is
        // among them. The indices the moved pages held become the ones behind them, shifted down
        // by what left, so every page the tab hides keeps hiding the same page.
        tab.hidden = tab.hidden.iter().map(|p| p - pages.iter().filter(|d| *d < p).count()).collect();
        tab.hidden.sort_unstable();
        tab.hidden.dedup();
    }

    /// Note that `pages` pages came into `to` at page `at`: what its tab hides after that point
    /// moves with them.
    pub fn came(&mut self, to: DocId, at: usize, pages: usize) {
        let Some(tab) = self.files.iter_mut().find(|f| f.doc == to) else { return };
        for p in &mut tab.hidden {
            if *p >= at {
                *p += pages;
            }
        }
    }

    /// A page inserted at `at` in `doc`: every hidden page after it moves up one.
    pub fn inserted(&mut self, doc: DocId, at: usize) {
        let Some(tab) = self.files.iter_mut().find(|f| f.doc == doc) else { return };
        for p in &mut tab.hidden {
            if *p >= at {
                *p += 1;
            }
        }
    }

    /// Throw the record of what `doc`'s tab hides away: what a file shows once the move that took
    /// pages from it has been undone again (the viewer does not see undos, so the tab goes back to
    /// showing the whole file, which is never wrong).
    pub fn showed_all(&mut self, doc: DocId) {
        if let Some(tab) = self.files.iter_mut().find(|f| f.doc == doc) {
            tab.hidden.clear();
        }
    }

    /// Pages `deleted` in `doc` fall out of its record, and the pages after them move down.
    pub fn deleted(&mut self, doc: DocId, deleted: &[usize]) {
        let Some(tab) = self.files.iter_mut().find(|f| f.doc == doc) else { return };
        if deleted.is_empty() {
            return;
        }
        tab.hidden = tab.hidden.iter().filter(|p| !deleted.contains(p)).map(|p| p - deleted.iter().filter(|d| *d < p).count()).collect();
        tab.hidden.sort_unstable();
        tab.hidden.dedup();
    }

    /// Pages `pages` (ascending) moved inside `doc` to gap `to`: what the tab hides follows the
    /// pages around it.
    pub fn reordered(&mut self, doc: DocId, pages: &[usize], to: usize) {
        let Some(tab) = self.files.iter_mut().find(|f| f.doc == doc) else { return };
        let Some(first) = pages.first().copied() else { return };
        let count = pages.len();
        if tab.hidden.is_empty() || (first == to) {
            return;
        }
        for p in &mut tab.hidden {
            if to < first && *p >= to && *p < first {
                *p += count;
            } else if to > first && *p > first && *p < to {
                *p -= count;
            }
        }
        tab.hidden.sort_unstable();
        tab.hidden.dedup();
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

    #[test]
    fn taking_pages_out_of_a_file_leaves_the_rest_where_they_are() {
        let (_session, first, second) = two_documents();
        let mut files = OrganizeFiles::default();
        files.sync(first, "first.pdf", &open(first, second));
        files.took(first, &[1]);
        assert_eq!(files.pages_shown(first, &[0, 1, 2]), vec![0, 2]);
        assert_eq!(files.tab(first).map(|f| f.shown(2)), Some(1), "a tab counts what it shows");
        assert_eq!(files.pages_shown(second, &[0, 1, 2]), vec![0, 1, 2], "the destination shows everything");
        // Two pages at once, the first and the last.
        files.took(second, &[0, 2]);
        assert_eq!(files.pages_shown(second, &[0, 1, 2]), vec![1]);
    }

    #[test]
    fn pages_that_come_into_a_file_shift_what_its_tab_hides() {
        let (_session, first, second) = two_documents();
        let mut files = OrganizeFiles::default();
        files.sync(first, "first.pdf", &open(first, second));
        // This file gave page 2 away, so it shows 0 and 1.
        files.took(first, &[2]);
        // A page comes in at the front: what was hidden is now page 3.
        files.came(first, 0, 1);
        assert_eq!(files.pages_shown(first, &[0, 1, 2, 3]), vec![0, 1, 2]);
        assert_eq!(files.tab(first).map(|f| f.hidden.clone()), Some(vec![3]));
    }

    #[test]
    fn a_page_inserted_or_deleted_keeps_the_record_true() {
        let (_session, first, second) = two_documents();
        let mut files = OrganizeFiles::default();
        files.sync(first, "first.pdf", &open(first, second));
        files.took(first, &[2]);
        files.inserted(first, 0);
        assert_eq!(files.tab(first).map(|f| f.hidden.clone()), Some(vec![3]), "pushed up by the insert");
        files.deleted(first, &[0]);
        assert_eq!(files.tab(first).map(|f| f.hidden.clone()), Some(vec![2]), "and back down");
        // A hidden page deleted elsewhere leaves the record of the one still taken alone.
        files.deleted(first, &[2]);
        assert!(files.tab(first).map(|f| f.hidden.is_empty()).unwrap_or(false));
    }

    #[test]
    fn pages_moved_inside_a_file_carry_the_record_with_them() {
        let (_session, first, second) = two_documents();
        let mut files = OrganizeFiles::default();
        files.sync(first, "first.pdf", &open(first, second));
        // Page 2 went to another file, so this one shows 0, 1 and 3.
        files.took(first, &[2]);
        assert_eq!(files.pages_shown(first, &[0, 1, 2, 3]), vec![0, 1, 3]);
        // Page 0 moved before page 1 (gap 1 is where it already is, so gap 2): the taken page
        // keeps its place, still the third.
        files.reordered(first, &[0], 2);
        assert_eq!(files.tab(first).map(|f| f.hidden.clone()), Some(vec![2]));
        // Dragged past it to the end instead: the taken page is the second now, index 1.
        files.reordered(first, &[1], 4);
        assert_eq!(files.tab(first).map(|f| f.hidden.clone()), Some(vec![1]));
        // And a page moved to the front pushes it back up.
        files.reordered(first, &[3], 0);
        assert_eq!(files.tab(first).map(|f| f.hidden.clone()), Some(vec![2]));
    }
}
