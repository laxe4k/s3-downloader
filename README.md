# S3 Downloader

A desktop application for downloading files from public S3-compatible buckets. Configure a bucket URL, choose a local destination, and synchronize its files with a few clicks.

## Features

- Check whether a bucket URL returns a valid S3 listing.
- Download all files, or optionally filter by file extension.
- Exclude selected bucket paths.
- Choose the number of simultaneous downloads (1–32).
- View live progress and a color-coded activity log.
- Cancel a download while it is running.
- Skip unchanged files between runs using ETag, size, and modification time metadata. A local index is stored as `.s3-image-downloader-index.tsv` in the destination folder.
- Retry temporary network and server errors up to four times.

## Requirements

- Rust and Cargo (stable).
- A publicly readable S3-compatible bucket with object listing enabled.

## Run

```powershell
cargo run
```

Build an optimized executable:

```powershell
cargo build --release
```

The executable is written to `target/release/` (`target/debug/` for the default development build).

## Use

1. Enter the bucket's base URL, then select **Verify** to check its listing.
2. Choose a local destination folder.
3. Optionally enter excluded bucket paths, one per line.
4. Optionally enter extensions separated by commas, such as `.png, .jpg, .pdf`. Leave the field empty to download every file.
5. Set the desired parallel download count and start the download.

Excluded paths are relative to the bucket. For example, `private/` excludes objects whose keys begin with that prefix.

## Notes

- The application downloads objects that the bucket permits it to list and read. It does not configure credentials or upload files.
- Folder marker keys ending in `/` are ignored; folders are created as needed for downloaded files.
- Files already present are skipped when the saved metadata matches. If no matching index entry exists, the local file's MD5 is compared with the bucket ETag before downloading again.
