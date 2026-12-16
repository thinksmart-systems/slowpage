# Apple Books on macOS

This note records what the `spike-library` crate reads today. Paths come from the spike brief and need a pass on a live Mac library before we treat them as final.

Home and Library use the same import queue and display the result from the same `Catalog`.

## Library database

- Directory: `~/Library/Containers/com.apple.iBooksX/Data/Documents/BKLibrary/`
- File pattern: `BKLibrary-*.sqlite` (newest modification time wins)
- Table: `ZBKLIBRARYASSET`
- Columns this reader uses (our names, not Apple’s):
  - Asset id (`ZASSETID`)
  - Title (`ZTITLE`)
  - Author (`ZAUTHOR`)
  - File path (`ZPATH`)
  - Store id (`ZSTOREID`) — non-empty means FairPlay store book; the file is never opened
  - Content type (`ZCONTENTTYPE`) — see below

If `ZSTOREID` is missing from the table, the catalog is unreadable with zero books.

Content type `5` is a series container, not a book, and is omitted from the shelf. Type `6` is an audiobook hint when nothing on disk is a readable EPUB or PDF ([independent mapping from cider-cli `books.rs`](https://docs.rs/cider-cli/latest/src/cider/sources/books.rs.html), not an Apple document). An EPUB file, an exploded EPUB directory (`META-INF/container.xml`), or a PDF on disk wins over the integer ([Kevin Aleman’s model overview](https://kevinaleman.com/the-apple-books-data-model-1f8h/)).

## Book files

Typical roots (verify on hardware):

- `~/Library/Mobile Documents/iCloud~com~apple~iBooks/Documents/`
- `~/Library/Containers/com.apple.BKAgentService/Data/Documents/iBooks/Books/`

A missing file with a sibling `.{name}.icloud` placeholder, or a path ending in `.icloud`, is listed as not downloaded. The placeholder is not read ([iCloud file status](https://support.apple.com/guide/mac-help/check-icloud-drive-file-folder-status-mac-mchlc994344b/mac), [robotsprocket on EPUB repair](https://robotsprocket.com/fixing-epub-files-from-apple-books/)).

`SUPERREADER_LIBRARY`, when set, is the Apple Books root the import button reads. `SUPERREADER_CALIBRE` is the folder the calibre button reads. A path passed to the app (`open -a` or a dropped file) skips the shelf when it is an EPUB file, an exploded EPUB directory, or a PDF.

## Import and reading

Home and Library show the checked record count and the number of locally readable books. The first readable book is available while the rest of the index is scanned. Cancel or Escape restores the previous collection. PDF cover rendering runs after the collection is available.

The scanner checks the macOS dataless flag before entering EPUB packages or extracting covers. At the end of the scan, iCloud titles join the same searchable collection. Their files are requested individually through [FileManager](https://developer.apple.com/documentation/foundation/filemanager/startdownloadingubiquitousitem%28at%3A%29) only when selected. The reader rechecks availability within the allowed book roots before opening. A failed request can be retried, and a missing file address directs the reader to Apple Books.

## Permissions

On first use, Slowpage reads the Apple Books container only when the reader chooses Apple Books. Subsequent launches restore previously connected sources from `settings.json`. A permission failure does not add a new source or remove books already on the shelf.

The Mac bundle supplies a localized [reason for requesting access](https://developer.apple.com/documentation/bundleresources/information-property-list/nsappdatausagedescription). If access is denied, Home and Library explain where to review [Files & Folders](https://support.apple.com/guide/mac-help/mchld5a35146/mac). On either page, **打开系统设置** opens **隐私与安全 → 文件与文件夹**. Allow access for **慢卷** and return to Slowpage. While the notice is open, returning retries the denied source once per activation. A successful import clears the notice. Closing the notice stops automatic retries. You can also choose **选择书籍文件夹** or open a single book. Closing the folder picker without a selection leaves the library alone.

## Calibre second source

A folder whose root contains `metadata.db` is a Calibre library. Field names follow the [Calibre database API](https://manual.calibre-ebook.com/db_api.html); the SQL and schema are ours, not copied from calibre.

Choosing calibre uses `~/Calibre Library` when it contains `metadata.db`. Otherwise the folder picker opens.

## Read-only snapshot

The crate copies `BKLibrary-*.sqlite` (and `-wal`/`-shm` when present) into `{support}/library-copies/{pid}-{n}/`, opens the copy read-only with rusqlite, and deletes the directory on drop. The original files are never written.

## Annotations (later slice)

Not read in this tracer. For a future import, Kevin Aleman lists `AEAnnotation` under `~/Library/Containers/com.apple.iBooksX/Data/Documents/AEAnnotation/`, table `ZAEANNOTATION`, joined on `ZANNOTATIONASSETID = ZASSETID` ([same article](https://kevinaleman.com/the-apple-books-data-model-1f8h/)). Columns named there include annotation type, location, note text, highlight style, and creation time. Treat that list as independent observation, not Apple documentation.

## DRM and backups

Store ids gate FairPlay content. Do not open those files ([forum notes on EPUB export](https://forums.zotero.org/discussion/118029/epub-book-import-from-apple-books-library), [Mavericks-era extraction write-up](https://www.simon.me.uk/2014/690_extracting-ebooks-from-apple-ibooks-for-mavericks/), [Stack Exchange backup discussion](https://apple.stackexchange.com/questions/163131/what-is-the-best-way-to-backup-epub-and-pdf-books-in-ibooks)).

## Still missing

Writing to either library, metadata editing, plugins, book sources, search, sorting, filters, annotation import, and opening `gpt3.pdf` from a library row without the shelf `open` command.
