#include "revisiondialog.h"

#include "filestate.h"
#include "syncclient.h"

#include <KLocalizedString>

#include <QDBusConnection>
#include <QDateTime>
#include <QDialogButtonBox>
#include <QHeaderView>
#include <QLabel>
#include <QLocale>
#include <QMessageBox>
#include <QPushButton>
#include <QRegularExpression>
#include <QTreeWidget>
#include <QVBoxLayout>

namespace k1drive
{

namespace
{
/// The column a row keeps its revision's id in, under IdRole, and its name,
/// under NameRole.
constexpr int IdColumn = 0;
constexpr int IdRole = Qt::UserRole;
constexpr int NameRole = Qt::UserRole + 1;

/// When a version was saved, as the locale writes a date and a time, and with the seconds:
/// two versions saved within one minute are two rows a person tells apart.
QString savedAt(const QLocale &locale, qint64 seconds)
{
    QString format = locale.dateTimeFormat(QLocale::ShortFormat);
    // The minutes are `mm` or, in some locales, `m`.
    if (!format.contains(QLatin1Char('s'))) {
        format.replace(QRegularExpression(QStringLiteral("(m+)")), QStringLiteral("\\1:ss"));
    }
    return locale.toString(QDateTime::fromSecsSinceEpoch(seconds), format);
}
} // namespace

RevisionDialog::RevisionDialog(const QString &path, const QString &service, QWidget *parent)
    : QDialog(parent)
    , m_client(new SyncClient(QDBusConnection::sessionBus(), this))
    , m_path(path)
    , m_service(service)
    , m_status(new QLabel(this))
    , m_list(new QTreeWidget(this))
{
    setObjectName(QStringLiteral("k1drive_revision_dialog"));
    // Close, Escape and the window's own button all come here. A restore's
    // answer is heard by the dialog alone, so while one runs the dialog stays,
    // hidden; otherwise it goes.
    connect(this, &QDialog::finished, this, [this]() {
        if (!m_restoring) {
            deleteLater();
        }
    });
    setWindowTitle(i18nc("@title:window", "Version History — %1", fileName(path)));
    resize(640, 360);

    m_status->setObjectName(QStringLiteral("k1drive_revision_status"));
    m_status->setTextFormat(Qt::PlainText);
    m_status->setWordWrap(true);

    m_list->setObjectName(QStringLiteral("k1drive_revisions"));
    m_list->setHeaderLabels({i18nc("@title:column", "Modified"), i18nc("@title:column", "Modified by"), i18nc("@title:column", "Size")});
    m_list->setRootIsDecorated(false);
    m_list->setAlternatingRowColors(true);
    m_list->header()->setSectionResizeMode(QHeaderView::ResizeToContents);
    m_list->header()->setSectionResizeMode(1, QHeaderView::Stretch);
    m_list->header()->setStretchLastSection(false);

    auto *buttons = new QDialogButtonBox(QDialogButtonBox::Close, this);
    m_restore = buttons->addButton(i18nc("@action:button", "Restore"), QDialogButtonBox::ActionRole);
    m_restore->setObjectName(QStringLiteral("k1drive_restore_revision"));
    m_reload = buttons->addButton(i18nc("@action:button", "Reload"), QDialogButtonBox::ActionRole);
    m_reload->setObjectName(QStringLiteral("k1drive_reload_revisions"));
    connect(buttons, &QDialogButtonBox::rejected, this, &QDialog::close);
    connect(m_reload, &QPushButton::clicked, this, [this]() {
        load(QString());
    });
    connect(m_restore, &QPushButton::clicked, this, &RevisionDialog::askToRestore);
    connect(m_list, &QTreeWidget::itemSelectionChanged, this, &RevisionDialog::updateButtons);

    auto *layout = new QVBoxLayout(this);
    layout->addWidget(m_status);
    layout->addWidget(m_list);
    layout->addWidget(buttons);
    load(QString());
}

void RevisionDialog::say(const QString &text)
{
    m_status->setText(text);
    m_status->setVisible(!text.isEmpty());
}

void RevisionDialog::load(const QString &notice)
{
    m_busy = true;
    m_etag.clear();
    m_list->clear();
    updateButtons();
    say(notice.isEmpty() ? i18nc("@info", "Asking %1 for the versions of “%2”…", m_service, fileName(m_path)) : notice);
    m_client->askRevisions(m_path, m_service, this, [this, notice](const std::optional<FileRevisions> &revisions, const QString &why) {
        m_busy = false;
        if (revisions) {
            fill(*revisions, notice);
        } else {
            say(notice.isEmpty() ? why : notice + QLatin1Char('\n') + why);
        }
        updateButtons();
    });
}

void RevisionDialog::fill(const FileRevisions &revisions, const QString &notice)
{
    m_etag = revisions.etag;
    const QLocale locale;
    for (const FileRevision &revision : revisions.revisions) {
        // A version is named by its time; one with none by its id.
        const QString name = revision.modifiedAt > 0 ? savedAt(locale, revision.modifiedAt) : revision.id;
        // The first is the file's content now.
        const QString shown = m_list->topLevelItemCount() == 0 ? i18nc("@item:intable the version that is the file's content now", "%1 (current)", name) : name;
        const QString size = revision.size >= 0 ? locale.formattedDataSize(revision.size) : QString();
        auto *row = new QTreeWidgetItem(m_list, {shown, revision.modifiedBy, size});
        row->setData(IdColumn, IdRole, revision.id);
        row->setData(IdColumn, NameRole, name);
    }
    if (revisions.revisions.isEmpty()) {
        const QString none = i18nc("@info", "%1 keeps no versions of “%2”.", m_service, fileName(m_path));
        say(notice.isEmpty() ? none : notice + QLatin1Char('\n') + none);
    } else {
        say(notice);
    }
}

void RevisionDialog::updateButtons()
{
    m_reload->setEnabled(!m_busy);
    const QList<QTreeWidgetItem *> selected = m_list->selectedItems();
    // The current revision is the file's content already.
    m_restore->setEnabled(!m_busy && !m_etag.isEmpty() && !selected.isEmpty() && m_list->indexOfTopLevelItem(selected.first()) > 0);
}

void RevisionDialog::askToRestore()
{
    const QList<QTreeWidgetItem *> selected = m_list->selectedItems();
    if (!m_restore->isEnabled() || selected.isEmpty()) {
        return;
    }
    const QString id = selected.first()->data(IdColumn, IdRole).toString();
    const QString name = selected.first()->data(IdColumn, NameRole).toString();
    auto *question = new QMessageBox(QMessageBox::Question,
                                     i18nc("@title:window", "Restore Version"),
                                     i18nc("@info %1 is when the version was saved",
                                           "Make the version of %1 the current content of “%2” in %3? The current content stays among its versions.",
                                           name,
                                           fileName(m_path),
                                           m_service),
                                     QMessageBox::Yes | QMessageBox::Cancel,
                                     this);
    question->setTextFormat(Qt::PlainText);
    question->setAttribute(Qt::WA_DeleteOnClose);
    question->setDefaultButton(QMessageBox::Cancel);
    question->button(QMessageBox::Yes)->setText(i18nc("@action:button", "Restore"));
    connect(question, &QMessageBox::finished, this, [this, id, name](int answer) {
        if (answer == QMessageBox::Yes) {
            restore(id, name);
        }
    });
    question->open();
}

void RevisionDialog::restore(const QString &revisionId, const QString &name)
{
    m_busy = true;
    m_restoring = true;
    updateButtons();
    say(i18nc("@info %1 is when the version was saved", "Restoring the version of %1 in %2…", name, m_service));
    m_client->restoreRevision(m_path, m_etag, revisionId, m_service, this, [this, name](const QString &why) {
        m_busy = false;
        m_restoring = false;
        // Closed while it ran: a restore made needs nothing more said, and one
        // that was not brings the dialog back with why.
        if (!isVisible()) {
            if (why.isEmpty()) {
                deleteLater();
                return;
            }
            show();
            raise();
        }
        if (why.isEmpty()) {
            load(i18nc("@info %1 is when the version was saved",
                       "“%2” has the content of the version of %1 in %3 now. The file here follows at the next sync.",
                       name,
                       fileName(m_path),
                       m_service));
            return;
        }
        say(why);
        updateButtons();
    });
}

} // namespace k1drive
