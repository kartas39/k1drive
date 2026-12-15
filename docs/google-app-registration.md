# Your app registration for Google Drive

KOneDrive signs in to Google Drive with an app registration of your own, which Google Cloud's
console calls an OAuth client. You make it once, in Google Cloud, under the same Google account
you will sync, in the four steps below. It costs nothing, and nobody but you can sign in with it.

Google renames things on these pages from time to time: if a name here is missing, look for the
nearest one.

## 1. Make the client in Personal mode

Open [Personal mode](https://console.cloud.google.com/auth/overview/personal) and sign in with the
Google account you will sync. Make nothing before it: Personal mode makes its own project, named
`Personal Mode app`, and a project made beforehand has no place for its client.

Follow its steps:

- **Application type**: **Desktop app**.
- **Name**: anything, such as `KOneDrive`. It is the client's name, not the project's.

In Personal mode only the account that made the project can sign in with its client, and Google
asks for no consent screen, no verification and no publishing. The choice cannot be undone for
this project.

## 2. Keep the client ID and the secret

At the end Google shows the **Client ID** and the **Client secret**, and offers them as a JSON
file: download it. The secret is shown only this once; later the client's page shows only its
last characters. If you lose it, choose **Add secret** on that page, and use the new one.

The file holds both, as `client_id` and `client_secret`. Nobody else should read it: once
KOneDrive has signed in, delete it.

## 3. Enable the Google Drive API

Personal mode does not do this step. Open the
[Google Drive API](https://console.cloud.google.com/apis/library/drive.googleapis.com), check that
the console shows `Personal Mode app` at the top, and choose **Enable**. The page that opens, with
charts, means it is on.

## 4. Sign in with it

In KOneDrive:

- for a new account, choose **Add Google Drive…** in the menu of **Add Account**, or on the first
  page when there is no account yet;
- for an account you have, choose **Change…** beside **App registration** on its **Account
  Settings**, and sign in again. Its folder and its files stay as they are.

Fill in **Client ID** and **Client secret**, and choose whether the folder syncs both ways. The
browser opens Google's sign-in: sign in with the same Google account, and allow access to your
Google Drive. KOneDrive keeps the secret with the account's sign-in, in its secret store, never in
its settings file.

From the command line, it is
`konedrivectl account add --service google-drive --client-id <id> --mode <mode>` and
`konedrivectl account app-registration --client-id <id>`; each asks for the secret
([command-line.md](command-line.md)).

**Another Google account** needs a client of its own: make these four steps again, signed in to
Google Cloud as that account.

## If the sign-in fails

Google shows an error instead of its sign-in page, or KOneDrive says it:

| Error | What is wrong | Where to fix it |
|---|---|---|
| `client_user_mismatch` | You signed in with another Google account than the one that made the client. Sign in with that account, or make a client under the account you want to sync. | Steps 1 to 4 |
| `admin_policy_enforced` | The administrator of your organization's Google Workspace does not allow apps of your own. Only the administrator can allow it. | Your administrator |
| `deleted_client` | The client was deleted in Google Cloud. Make a new one, and change the app registration to it. | Steps 1, 2 and 4 |
| The Google Drive API is not enabled | The sign-in went through, but Google refuses every request to the drive (`accessNotConfigured`). | Step 3 |
