// "Version History…": the revisions the account's cloud keeps of one file,
// newest first, and Restore, which makes an earlier one the file's current
// content in the cloud once the question is answered. The file here follows
// at the next sync; the dialog changes nothing here. A revision is what the
// clouds, and every text the dialog shows, call a version: `version` names a
// version of an item in the daemon's store. A version is named by its time:
// Google Drive's ids tell a person nothing, and one dialog names a version
// one way for both services. One with no time is named by its id.
//
// The dialog has a SyncClient of its own, so that its calls go with it and
// never outlive it: it deletes itself when it is closed -- but while a
// restore runs, which for Google Drive is a download and an upload of
// minutes. Then it is only hidden, so that its answer is still heard: a
// restore that failed shows the dialog again with why, and one that was made
// deletes it.

#pragma once

#include <QDialog>

class QLabel;
class QPushButton;
class QTreeWidget;

namespace k1drive
{

class SyncClient;
struct FileRevisions;

class RevisionDialog : public QDialog
{
public:
    /// The dialog of the file at `path` of an account of `service`, the
    /// service's name as the menu named it.
    RevisionDialog(const QString &path, const QString &service, QWidget *parent);

    const QString &path() const
    {
        return m_path;
    }

private:
    /// Reads the revisions again; `notice` is said above them.
    void load(const QString &notice);
    void fill(const FileRevisions &revisions, const QString &notice);
    void updateButtons();
    void askToRestore();
    void restore(const QString &revisionId, const QString &name);
    void say(const QString &text);

    SyncClient *m_client;
    QString m_path;
    QString m_service;
    /// What RestoreRevision() names: the eTag the revisions shown were read
    /// with; empty while none are.
    QString m_etag;
    /// A call is under way: Reload and Restore wait for it.
    bool m_busy = false;
    /// A restore is under way: the dialog closed meanwhile only hides.
    bool m_restoring = false;
    QLabel *m_status;
    QTreeWidget *m_list;
    QPushButton *m_restore;
    QPushButton *m_reload;
};

} // namespace k1drive
