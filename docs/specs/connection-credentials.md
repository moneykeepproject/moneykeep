# Spec: Moving a connection's credential, and the copy set's release note

- **Area / module:** connectivity (`bank-feeds`), book encryption, release checks
- **Spec writer:** Claude session 2027-01-01 (spec-writer role; no target or prior-art source read)
- **Date:** 2027-01-01
- **Status:** draft

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Spec | `connectivity.md` (Secrets, `connect.disconnect`, unused credentials) | Where a credential is kept: inside a password-protected book, else the operating system's credential store |
| 2 | Spec | `book-encryption.md` (Encrypt, Remove encryption) | Taking the encryption off deletes every credential kept in the book |
| 3 | Spec | `crates-for-other-apps.md` (Releases) | "A release's notes name the copy set and say that it builds on its own from that release" |
| 4 | Report | MoneyKeep EZ, `docs/implementation/stage-8.md`, "What MoneyKeep needs" | No command moves a credential between the two places |
| 5 | Check | This repository, 2027-01-01 | The notes of 0.1.5 to 0.1.13 do not name the copy set. MoneyKeep EZ's copy task refuses a release whose notes do not |
| 6 | Owner decision | 2026-11-19: in MoneyKeep EZ the credential moves by itself when the book's password is set or taken off. 2027-01-01: write this for a MoneyKeep release | |

No target product was observed.

## Purpose

A bank connection's credential is kept in one of two places, and setting or taking off a
book's password changes which place is right. Today nothing moves it: after a password is
set it stays outside the book, and taking the password off deletes one kept inside, so
the person must get a new setup token. This spec adds the move, and restores the release
note that lets another Keep app copy MoneyKeep's crates.

## Behaviour

### Part A: `connect.move_credential`

| Command | Mutates | MCP | Arguments |
|---|---|---|---|
| `connect.move_credential` | yes | **no** (handles a secret) | `connection` (an id, or all), `to`: `book` or `store` |

- It covers every provider whose credential is kept this way, not only SimpleFIN.
- **`to: book`** is refused when the book has no password. **`to: store`** is refused
  when the computer has no usable credential store (`no_secure_storage`). `to: store`
  works while the book still has its password, so it can run before the encryption is
  taken off.
- **The steps, for each connection:**
  1. Read the credential where it is.
  2. Write it to the new place.
  3. Read it back from the new place and compare.
  4. Point the connection's record at the new place, and save the book.
  5. Only after the book is saved, delete the old copy.
- **A failure in steps 1 to 4** leaves the record and the old copy as they were, and
  removes the new copy if it can. The credential still works from its old place.
- **A failure in step 5** is not a failure of the move. The old copy is then an unused
  credential, which the existing unused-credentials list finds and the existing command
  deletes.
- A connection already in the right place, or with no credential, is left alone.
- **The answer** lists each connection with `moved`, `already_there`, `none` or `failed`
  (with a plain reason), and whether an old copy was left. One connection's failure does
  not stop the others.
- It is audited as "Moved a bank connection's credential", with the connection and the
  two places. It is **not undoable**: undoing an earlier change must never point a
  record at a place the credential has left.
- The credential never appears in the answer, the audit log, an error or a log.
- The book's id, the connection's id and the credential store's service name do not
  change.

### Part B: how a caller uses it

- **Setting a password:** encrypt, then move all `to: book`.
- **Taking a password off:** move all `to: store`, then remove the encryption. If
  removing it fails, move all back `to: book`.
- `remove_encryption` itself is unchanged: what is still in the book when it runs is
  deleted.

MoneyKeep's own Settings > Security uses the command the same way, so a MoneyKeep book
keeps its connections through a password change too. When a credential cannot be moved
before the encryption is removed, the existing confirmation says which connections will
have to be connected again.

### Part C: the release note

- `cargo xtask ci` fails when the release notes of the version in `Cargo.toml` do not
  name all seven crates of the copy set, each in code marks, and contain the words "on
  its own". The 0.1.4 notes show the paragraph.
- The notes of releases already published are not changed.

## Ledger effect

Non-posting.

## Settings

None.

## Edge cases

- **The book is locked or closed** part-way: steps 1 to 4 are one save of the book, so
  the record says either the old place or the new one, and the credential is there.
- **The credential store answers the write but loses it** (step 3 finds nothing or
  something else): the move fails and the old copy stays.
- **The book was copied to another computer:** its store has no credential to read. The
  answer is `failed`, and the connection keeps the existing "reconnect" message.
- **A sync is running:** the command is refused until it ends.
- **A disabled connection** moves like any other.

## Acceptance tests

CM1. A connection made without a password, then `encrypt` and `to: book`: the credential
     is in the book, none is in the store (a fake), and a sync works.
CM2. A connection made under a password, then `to: store` and `remove_encryption`: the
     credential is in the store, and a sync works with no new setup token.
CM3. `to: book` on a book with no password is refused; `to: store` with no store is
     refused with `no_secure_storage`. Nothing changes.
CM4. A store that fails on write, and one that answers the write and returns something
     else on read: `failed`, the record and the old copy are unchanged, a sync works.
CM5. A book save that fails at step 4: the record and the old copy are unchanged.
CM6. A store that fails on delete: `moved` with an old copy left; the unused-credentials
     list shows it after its usual day, and deleting it leaves the connection working.
CM7. Two connections, one of which fails: the other moves.
CM8. Undo after a move undoes the change before it, and the connection still works.
CM9. The credential is in no answer, audit record, error or log. The command is not among
     the MCP tools.
CM10. In the app, setting and then taking off a password keeps a connection working.
CM11. With the copy set's paragraph taken out of the current version's release notes, the
     new check fails and names the file.
CM12. `cargo xtask standalone` passes, and no existing public item of the seven crates
     changes.

## Open points

- None.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
